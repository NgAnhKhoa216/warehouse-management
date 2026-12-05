use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgExecutor, PgPool};

use crate::error::{validation, AppResult};

pub const KEYS: &[&str] = &["company", "backup", "security", "phat"];

pub async fn get<T: DeserializeOwned + Default>(db: impl PgExecutor<'_>, key: &str) -> AppResult<T> {
    let v: Option<Value> = sqlx::query_scalar("SELECT value FROM application_settings WHERE key = $1")
        .bind(key)
        .fetch_optional(db)
        .await?;
    Ok(v.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default())
}

pub async fn all(pool: &PgPool) -> AppResult<Value> {
    let rows: Vec<(String, Value)> = sqlx::query_as("SELECT key, value FROM application_settings ORDER BY key")
        .fetch_all(pool)
        .await?;
    Ok(Value::Object(rows.into_iter().collect()))
}

/// Merges `patch` into the stored JSON for `key` (shallow merge).
pub async fn update(db: impl PgExecutor<'_>, key: &str, patch: &Value) -> AppResult<()> {
    if !KEYS.contains(&key) {
        return Err(validation(format!("Unknown setting '{key}'")));
    }
    if !patch.is_object() {
        return Err(validation("Setting value must be an object"));
    }
    sqlx::query(
        "INSERT INTO application_settings (key, value) VALUES ($1, $2)
         ON CONFLICT (key) DO UPDATE SET value = application_settings.value || EXCLUDED.value, updated_at = now()",
    )
    .bind(key)
    .bind(patch)
    .execute(db)
    .await?;
    Ok(())
}

#[derive(Deserialize, Serialize)]
#[serde(default)]
pub struct Security {
    pub max_failed_logins: i32,
    pub lockout_minutes: i64,
}
impl Default for Security {
    fn default() -> Self {
        Security { max_failed_logins: 5, lockout_minutes: 15 }
    }
}
pub async fn security(pool: &PgPool) -> AppResult<Security> {
    get(pool, "security").await
}

#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(default)]
pub struct BackupSettings {
    pub auto_enabled: bool,
    pub interval_hours: i64,
    pub directory: Option<String>,
    pub keep_last: usize,
    pub last_backup_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// Fines owed by an area (VND).
#[derive(Deserialize, Serialize)]
#[serde(default)]
pub struct Phat {
    /// Per return of goods the area received without reporting them; 0 = no fine.
    pub nhap_khong_bao: i64,
}
impl Default for Phat {
    fn default() -> Self {
        Phat { nhap_khong_bao: 10_000 }
    }
}
