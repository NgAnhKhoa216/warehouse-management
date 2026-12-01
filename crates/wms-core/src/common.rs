use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::error::{validation, AppResult};

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct ListParams {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub search: Option<String>,
    pub sort: Option<String>,
    pub dir: Option<String>,
    pub status: Option<String>,
    pub category_id: Option<Uuid>,
    pub warehouse_id: Option<Uuid>,
    pub location_id: Option<Uuid>,
    pub product_id: Option<Uuid>,
    pub supplier_id: Option<Uuid>,
    pub stock_status: Option<String>,
    pub date_from: Option<NaiveDate>,
    pub date_to: Option<NaiveDate>,
    pub txn_type: Option<String>,
    /// Export / print: return every row (capped) instead of one page.
    pub all: Option<bool>,
}

pub const EXPORT_LIMIT: i64 = 100_000;

impl ListParams {
    pub fn limit(&self) -> i64 {
        if self.all.unwrap_or(false) {
            EXPORT_LIMIT
        } else {
            self.page_size.unwrap_or(25).clamp(1, 500)
        }
    }
    pub fn offset(&self) -> i64 {
        if self.all.unwrap_or(false) {
            0
        } else {
            (self.page.unwrap_or(1).max(1) - 1) * self.limit()
        }
    }
    pub fn search_pattern(&self) -> Option<String> {
        self.search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")))
    }
    /// Resolves the requested sort against a whitelist of (key, SQL expression).
    pub fn order_by(&self, allowed: &[(&str, &str)], default: &str) -> String {
        match self.sort.as_deref().and_then(|k| allowed.iter().find(|(key, _)| *key == k)) {
            Some((_, expr)) => {
                let dir = if self.dir.as_deref() == Some("desc") { "DESC" } else { "ASC" };
                format!("{expr} {dir} NULLS LAST, {default}")
            }
            None => default.to_string(),
        }
    }
}

#[derive(Serialize)]
pub struct Page {
    pub items: Value,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

/// Runs a paginated query. `from_where` appends `FROM ... WHERE ...` (with binds) to the builder;
/// it is called twice (count + data). Rows are returned as JSON objects.
pub async fn paged<F>(pool: &PgPool, select: &str, from_where: F, order_by: &str, p: &ListParams) -> AppResult<Page>
where
    F: Fn(&mut QueryBuilder<'_, Postgres>),
{
    let mut count = QueryBuilder::new("SELECT count(*) ");
    from_where(&mut count);
    let total: i64 = count.build_query_scalar().fetch_one(pool).await?;

    let mut q = QueryBuilder::new("SELECT COALESCE(json_agg(t), '[]'::json) FROM (SELECT ");
    q.push(select).push(" ");
    from_where(&mut q);
    q.push(" ORDER BY ").push(order_by);
    q.push(" LIMIT ").push_bind(p.limit()).push(" OFFSET ").push_bind(p.offset()).push(") t");
    let items: Value = q.build_query_scalar().fetch_one(pool).await?;
    Ok(Page { items, total, page: p.page.unwrap_or(1).max(1), page_size: p.limit() })
}

/// Like `paged`, but `inner` pushes a complete SELECT (may contain GROUP BY); it is wrapped
/// as a subquery so totals count result rows. Sort keys refer to the inner select's column names.
pub async fn paged_inner<F>(pool: &PgPool, inner: F, order_by: &str, p: &ListParams) -> AppResult<Page>
where
    F: Fn(&mut QueryBuilder<'_, Postgres>),
{
    let mut count = QueryBuilder::new("SELECT count(*) FROM (");
    inner(&mut count);
    count.push(") x");
    let total: i64 = count.build_query_scalar().fetch_one(pool).await?;

    let mut q = QueryBuilder::new("SELECT COALESCE(json_agg(t), '[]'::json) FROM (SELECT * FROM (");
    inner(&mut q);
    q.push(") x ORDER BY ").push(order_by);
    q.push(" LIMIT ").push_bind(p.limit()).push(" OFFSET ").push_bind(p.offset()).push(") t");
    let items: Value = q.build_query_scalar().fetch_one(pool).await?;
    Ok(Page { items, total, page: p.page.unwrap_or(1).max(1), page_size: p.limit() })
}

/// Fetches a single row as JSON (`None` when not found).
pub async fn one_json(pool: &PgPool, sql: &str, id: Uuid) -> AppResult<Option<Value>> {
    let wrapped = format!("SELECT row_to_json(t) FROM ({sql}) t");
    Ok(sqlx::query_scalar(&wrapped).bind(id).fetch_optional(pool).await?)
}

pub async fn list_json(pool: &PgPool, sql: &str, id: Uuid) -> AppResult<Value> {
    let wrapped = format!("SELECT COALESCE(json_agg(t), '[]'::json) FROM ({sql}) t");
    Ok(sqlx::query_scalar(&wrapped).bind(id).fetch_one(pool).await?)
}

pub fn required(field: &str, v: &str) -> AppResult<String> {
    let t = v.trim();
    if t.is_empty() {
        return Err(validation(format!("{field} is required")));
    }
    if t.len() > 200 {
        return Err(validation(format!("{field} is too long")));
    }
    Ok(t.to_string())
}

pub fn code(field: &str, v: &str) -> AppResult<String> {
    let t = required(field, v)?.to_uppercase();
    if t.len() > 50 || !t.chars().all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c)) {
        return Err(validation(format!("{field} may only contain letters, digits and - _ . / (max 50)")));
    }
    Ok(t)
}

pub fn opt(v: &Option<String>) -> Option<String> {
    v.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

pub fn status(v: &Option<String>, allowed: &[&str], default: &str) -> AppResult<String> {
    let s = v.as_deref().unwrap_or(default).to_uppercase();
    if allowed.contains(&s.as_str()) {
        Ok(s)
    } else {
        Err(validation(format!("Invalid status '{s}'")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_escapes_wildcards() {
        let p = ListParams { search: Some(" 50%_a ".into()), ..Default::default() };
        assert_eq!(p.search_pattern().unwrap(), "%50\\%\\_a%");
    }
    #[test]
    fn order_by_is_whitelisted() {
        let p = ListParams { sort: Some("name; DROP TABLE x".into()), dir: Some("desc".into()), ..Default::default() };
        assert_eq!(p.order_by(&[("name", "p.name")], "p.sku"), "p.sku");
        let p = ListParams { sort: Some("name".into()), dir: Some("desc".into()), ..Default::default() };
        assert_eq!(p.order_by(&[("name", "p.name")], "p.sku"), "p.name DESC NULLS LAST, p.sku");
    }
    #[test]
    fn code_validation() {
        assert_eq!(code("Code", " wh-01 ").unwrap(), "WH-01");
        assert!(code("Code", "a b").is_err());
    }
}
