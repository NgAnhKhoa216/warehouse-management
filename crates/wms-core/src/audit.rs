use chrono::Duration;
use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::common::{paged_inner, ListParams, Page};
use crate::error::AppResult;

pub async fn log(
    conn: &mut PgConnection,
    user_id: Option<Uuid>,
    action: &str,
    entity_type: &str,
    entity_id: Option<String>,
    details: Value,
) -> AppResult<()> {
    sqlx::query("INSERT INTO audit_logs (user_id, action, entity_type, entity_id, details) VALUES ($1,$2,$3,$4,$5)")
        .bind(user_id)
        .bind(action)
        .bind(entity_type)
        .bind(entity_id)
        .bind(details)
        .execute(conn)
        .await?;
    Ok(())
}

pub async fn log_pool(pool: &PgPool, user_id: Option<Uuid>, action: &str, entity_type: &str, entity_id: Option<String>, details: Value) -> AppResult<()> {
    let mut conn = pool.acquire().await?;
    log(&mut conn, user_id, action, entity_type, entity_id, details).await
}

pub async fn audit_logs(pool: &PgPool, p: &ListParams) -> AppResult<Page> {
    paged_inner(pool, |q| {
        q.push("SELECT a.id, a.occurred_at, a.action, a.entity_type, a.entity_id, a.details, u.username
                FROM audit_logs a LEFT JOIN users u ON u.id = a.user_id WHERE true");
        if let Some(pat) = p.search_pattern() {
            q.push(" AND (a.action ILIKE ").push_bind(pat.clone()).push(" OR a.entity_type ILIKE ").push_bind(pat.clone())
             .push(" OR u.username ILIKE ").push_bind(pat).push(")");
        }
        if let Some(d) = p.date_from { q.push(" AND a.occurred_at >= ").push_bind(d); }
        if let Some(d) = p.date_to { q.push(" AND a.occurred_at < ").push_bind(d + Duration::days(1)); }
    }, &p.order_by(&[("occurred_at", "occurred_at")], "id DESC"), p).await
}

pub async fn login_history(pool: &PgPool, p: &ListParams) -> AppResult<Page> {
    paged_inner(pool, |q| {
        q.push("SELECT h.id, h.occurred_at, h.username, h.success, h.reason FROM login_history h WHERE true");
        if let Some(pat) = p.search_pattern() { q.push(" AND h.username ILIKE ").push_bind(pat); }
        if let Some(d) = p.date_from { q.push(" AND h.occurred_at >= ").push_bind(d); }
        if let Some(d) = p.date_to { q.push(" AND h.occurred_at < ").push_bind(d + Duration::days(1)); }
    }, &p.order_by(&[("occurred_at", "occurred_at"), ("username", "username")], "id DESC"), p).await
}
