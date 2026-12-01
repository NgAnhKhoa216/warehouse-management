use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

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
