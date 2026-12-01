use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgPool, Postgres, QueryBuilder};

use crate::error::AppResult;

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct ListParams {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub search: Option<String>,
    pub sort: Option<String>,
    pub dir: Option<String>,
    pub date_from: Option<NaiveDate>,
    pub date_to: Option<NaiveDate>,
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

/// `inner` pushes a complete SELECT (may contain GROUP BY); it is wrapped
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
}
