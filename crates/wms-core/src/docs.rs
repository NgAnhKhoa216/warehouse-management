//! Helpers shared by inventory documents (receipts, issues, transfers, adjustments).

use sqlx::PgConnection;
use uuid::Uuid;

use crate::error::{validation, AppError, AppResult};

/// Locks a document row and returns its status. `table` is always a compile-time constant.
pub async fn lock_status(conn: &mut PgConnection, table: &'static str, id: Uuid) -> AppResult<String> {
    sqlx::query_scalar(&format!("SELECT status FROM {table} WHERE id = $1 FOR UPDATE"))
        .bind(id)
        .fetch_optional(conn)
        .await?
        .ok_or_else(|| AppError::NotFound("Document".into()))
}

pub async fn require_draft(conn: &mut PgConnection, table: &'static str, id: Uuid) -> AppResult<()> {
    match lock_status(conn, table, id).await?.as_str() {
        "DRAFT" => Ok(()),
        s => Err(AppError::Conflict(format!("Only draft documents can be changed (current status: {s})"))),
    }
}

/// Returns the id of a document already created with this idempotency key.
pub async fn existing_by_request(conn: &mut PgConnection, table: &'static str, request_id: Option<Uuid>) -> AppResult<Option<Uuid>> {
    let Some(rid) = request_id else { return Ok(None) };
    Ok(sqlx::query_scalar(&format!("SELECT id FROM {table} WHERE request_id = $1"))
        .bind(rid)
        .fetch_optional(conn)
        .await?)
}

pub async fn ensure_active_warehouse(conn: &mut PgConnection, id: Uuid) -> AppResult<()> {
    let status: Option<String> = sqlx::query_scalar("SELECT status FROM warehouses WHERE id = $1")
        .bind(id)
        .fetch_optional(conn)
        .await?;
    match status.as_deref() {
        Some("ACTIVE") => Ok(()),
        Some(_) => Err(validation("The warehouse is inactive")),
        None => Err(AppError::NotFound("Warehouse".into())),
    }
}

pub async fn ensure_active_product(conn: &mut PgConnection, id: Uuid) -> AppResult<(String, bool, bool)> {
    let row: Option<(String, String, bool, bool)> =
        sqlx::query_as("SELECT sku, status, track_lots, track_expiry FROM products WHERE id = $1")
            .bind(id)
            .fetch_optional(conn)
            .await?;
    match row {
        Some((sku, s, lots, exp)) if s == "ACTIVE" => Ok((sku, lots, exp)),
        Some((sku, _, _, _)) => Err(validation(format!("Product {sku} is not active"))),
        None => Err(AppError::NotFound("Product".into())),
    }
}

pub fn non_empty<T>(items: &[T]) -> AppResult<()> {
    if items.is_empty() {
        return Err(validation("Add at least one line"));
    }
    if items.len() > 1000 {
        return Err(validation("A document can have at most 1000 lines"));
    }
    Ok(())
}
