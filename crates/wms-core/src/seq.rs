use chrono::{Datelike, NaiveDate};
use sqlx::PgConnection;

use crate::error::AppResult;

/// Allocates the next document number, e.g. `GR-2026-000042`. Runs inside the caller's
/// transaction; the row lock taken by the upsert serialises concurrent allocations.
pub async fn next_no(conn: &mut PgConnection, prefix: &str, date: NaiveDate) -> AppResult<String> {
    let year = date.year();
    let n: i64 = sqlx::query_scalar(
        "INSERT INTO document_sequences (prefix, year, last_value) VALUES ($1, $2, 1)
         ON CONFLICT (prefix, year) DO UPDATE SET last_value = document_sequences.last_value + 1
         RETURNING last_value",
    )
    .bind(prefix)
    .bind(year)
    .fetch_one(conn)
    .await?;
    Ok(format!("{prefix}-{year}-{n:06}"))
}
