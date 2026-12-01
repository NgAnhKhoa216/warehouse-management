use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::PgPool;

use crate::error::{AppError, AppResult};

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Connection settings. On Windows the installer writes them to
/// `%ProgramData%\WarehouseManagement\config\database.json`; in development use `WMS_DATABASE_URL`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DbConfig {
    #[serde(default = "default_host")]
    pub host: String,
    pub port: u16,
    pub database: String,
    pub username: String,
    pub password: String,
    /// Directory containing pg_dump / pg_restore (used for backups).
    #[serde(default)]
    pub pg_bin_dir: Option<PathBuf>,
}

fn default_host() -> String {
    "127.0.0.1".into()
}

impl std::fmt::Display for DbConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // never print the password
        write!(f, "postgres://{}@{}:{}/{}", self.username, self.host, self.port, self.database)
    }
}

impl DbConfig {
    pub fn from_url(url: &str) -> AppResult<Self> {
        let opts: PgConnectOptions = url
            .parse()
            .map_err(|e| AppError::Internal(format!("Invalid database URL: {e}")))?;
        // PgConnectOptions has no password getter; parse it ourselves.
        let password = url
            .split_once("://")
            .and_then(|(_, rest)| rest.split_once('@'))
            .and_then(|(cred, _)| cred.split_once(':'))
            .map(|(_, p)| p.to_string())
            .unwrap_or_default();
        Ok(DbConfig {
            host: opts.get_host().to_string(),
            port: opts.get_port(),
            database: opts.get_database().unwrap_or("wms").to_string(),
            username: opts.get_username().to_string(),
            password,
            pg_bin_dir: std::env::var_os("WMS_PG_BIN_DIR").map(PathBuf::from),
        })
    }

    pub fn from_file(path: &Path) -> AppResult<Self> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| AppError::Internal(format!("Cannot read {}: {e}", path.display())))?;
        serde_json::from_str(&raw)
            .map_err(|e| AppError::Internal(format!("Invalid database config {}: {e}", path.display())))
    }

    /// Resolution order: WMS_DATABASE_URL env var, then the config file.
    pub fn load(config_file: &Path) -> AppResult<Self> {
        if let Ok(url) = std::env::var("WMS_DATABASE_URL") {
            return Self::from_url(&url);
        }
        Self::from_file(config_file)
    }

    pub fn connect_options(&self) -> PgConnectOptions {
        PgConnectOptions::new()
            .host(&self.host)
            .port(self.port)
            .database(&self.database)
            .username(&self.username)
            .password(&self.password)
            .application_name("warehouse-management")
    }
}

pub async fn connect(cfg: &DbConfig) -> AppResult<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(8))
        .connect_with(cfg.connect_options())
        .await
        .map_err(|e| {
            AppError::Database(format!(
                "Cannot connect to PostgreSQL at {}:{} ({e}). Make sure the WMS-PostgreSQL service is running \
                 (services.msc) and that the database configuration is correct.",
                cfg.host, cfg.port
            ))
        })?;
    Ok(pool)
}

/// Applies pending migrations. Migrations are additive only; sqlx records applied versions
/// and checksums in `_sqlx_migrations`, so upgrades never re-run or rewrite old ones.
pub async fn migrate(pool: &PgPool) -> AppResult<()> {
    MIGRATOR
        .run(pool)
        .await
        .map_err(|e| AppError::Database(format!("Database migration failed: {e}")))
}

#[derive(Serialize)]
pub struct Health {
    pub ok: bool,
    pub server_version: String,
    pub database: String,
    pub latency_ms: u128,
    pub migrations_applied: i64,
}

pub async fn health(pool: &PgPool) -> AppResult<Health> {
    let t = std::time::Instant::now();
    let (server_version, database): (String, String) =
        sqlx::query_as("SELECT current_setting('server_version'), current_database()")
            .fetch_one(pool)
            .await?;
    // A fresh database (never migrated) has no _sqlx_migrations table: report 0.
    let migrated: bool = sqlx::query_scalar("SELECT to_regclass('_sqlx_migrations') IS NOT NULL").fetch_one(pool).await?;
    let migrations_applied: i64 = if migrated {
        sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations WHERE success").fetch_one(pool).await?
    } else {
        0
    };
    Ok(Health { ok: true, server_version, database, latency_ms: t.elapsed().as_millis(), migrations_applied })
}
