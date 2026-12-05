//! Backup / restore with PostgreSQL's own tools (pg_dump custom format, pg_restore).
//! Never copies data files of a running server.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use chrono::Utc;
use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;
use tokio::process::Command;

use crate::audit;
use crate::auth::CurrentUser;
use crate::db::DbConfig;
use crate::error::{validation, AppError, AppResult};
use crate::settings::{self, BackupSettings};

fn tool(cfg: &DbConfig, name: &str) -> PathBuf {
    let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    match &cfg.pg_bin_dir {
        Some(dir) => dir.join(exe),
        None => PathBuf::from(exe),
    }
}

fn command(cfg: &DbConfig, name: &str) -> Command {
    let mut c = Command::new(tool(cfg, name));
    // password goes through the environment, never the command line
    c.env("PGPASSWORD", &cfg.password)
        .env("PGHOST", &cfg.host)
        .env("PGPORT", cfg.port.to_string())
        .env("PGUSER", &cfg.username)
        .env("PGDATABASE", &cfg.database)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW: do not flash a console window
        c.creation_flags(0x0800_0000);
    }
    c
}

async fn run(mut c: Command, what: &str) -> AppResult<String> {
    let out = c.output().await.map_err(|e| {
        AppError::Internal(format!("Cannot start {what} ({e}). Check the PostgreSQL bin directory in the database configuration."))
    })?;
    if !out.status.success() {
        return Err(AppError::Internal(format!("{what} failed: {}", String::from_utf8_lossy(&out.stderr).trim())));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[derive(Serialize)]
pub struct BackupInfo {
    pub path: String,
    pub size_bytes: u64,
    pub created_at: chrono::DateTime<Utc>,
    pub tables: usize,
}

/// Validates a dump file with `pg_restore --list`; it must contain the WMS ledger table.
pub async fn validate(cfg: &DbConfig, file: &Path) -> AppResult<usize> {
    if !file.is_file() {
        return Err(validation(format!("Backup file not found: {}", file.display())));
    }
    let mut c = command(cfg, "pg_restore");
    c.arg("--list").arg(file);
    let listing = run(c, "pg_restore --list").await.map_err(|e| validation(format!("Not a valid backup file: {e}")))?;
    let tables = listing.lines().filter(|l| l.contains(" TABLE DATA ")).count();
    if !(listing.contains("TABLE DATA public voucher_lines") || listing.contains("TABLE DATA public inventory_transactions")) || !listing.contains("TABLE DATA public _sqlx_migrations") {
        return Err(validation("The file is a PostgreSQL backup but not of this application"));
    }
    Ok(tables)
}

pub fn default_file_name(prefix: &str) -> String {
    format!("{prefix}-{}.wmsbak", Utc::now().format("%Y%m%d-%H%M%S"))
}

/// Writes a compressed custom-format dump and validates it.
pub async fn backup(cfg: &DbConfig, target: &Path) -> AppResult<BackupInfo> {
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let tmp = target.with_extension("partial");
    let mut c = command(cfg, "pg_dump");
    c.arg("--format=custom").arg("--compress=6").arg("--no-owner").arg("--no-privileges").arg("--file").arg(&tmp);
    if let Err(e) = run(c, "pg_dump").await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(e);
    }
    let tables = match validate(cfg, &tmp).await {
        Ok(n) => n,
        Err(e) => {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(e);
        }
    };
    tokio::fs::rename(&tmp, target).await?;
    let size_bytes = tokio::fs::metadata(target).await?.len();
    Ok(BackupInfo { path: target.display().to_string(), size_bytes, created_at: Utc::now(), tables })
}

pub async fn backup_cmd(pool: &PgPool, cfg: &DbConfig, user: &CurrentUser, target: &Path) -> AppResult<BackupInfo> {
    let info = backup(cfg, target).await?;
    settings::update(pool, "backup", &json!({"last_backup_at": info.created_at})).await?;
    audit::log_pool(pool, Some(user.id), "BACKUP", "database", None, json!({"path": info.path, "size": info.size_bytes})).await?;
    Ok(info)
}

// Removes every table, view, function and type of the app in schema `public`, so a dump made by any
// older (or newer) version restores cleanly; `pg_restore --clean` alone cannot drop objects the dump
// does not know about (tables added by later versions keep foreign keys on the old ones).
const WIPE_SQL: &str = r#"
DO $wipe$
DECLARE r record;
BEGIN
  FOR r IN SELECT c.relname, c.relkind FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
           WHERE n.nspname = 'public' AND c.relkind IN ('r', 'p', 'v', 'm') AND pg_has_role(c.relowner, 'USAGE') LOOP
    EXECUTE format('DROP %s IF EXISTS public.%I CASCADE',
                   CASE r.relkind WHEN 'v' THEN 'VIEW' WHEN 'm' THEN 'MATERIALIZED VIEW' ELSE 'TABLE' END, r.relname);
  END LOOP;
  FOR r IN SELECT c.relname FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
           WHERE n.nspname = 'public' AND c.relkind = 'S' AND pg_has_role(c.relowner, 'USAGE') LOOP
    EXECUTE format('DROP SEQUENCE IF EXISTS public.%I CASCADE', r.relname);
  END LOOP;
  FOR r IN SELECT p.oid::regprocedure AS sig FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
           WHERE n.nspname = 'public' AND pg_has_role(p.proowner, 'USAGE') LOOP
    EXECUTE format('DROP ROUTINE IF EXISTS %s CASCADE', r.sig);
  END LOOP;
  FOR r IN SELECT t.typname FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace
           WHERE n.nspname = 'public' AND t.typtype IN ('e', 'd') AND pg_has_role(t.typowner, 'USAGE') LOOP
    EXECUTE format('DROP TYPE IF EXISTS public.%I CASCADE', r.typname);
  END LOOP;
END
$wipe$;
"#;

/// Restores a dump over the current database: validates the file, takes a safety backup
/// next to it, then wipes the app's objects and loads the dump in a single transaction
/// (all-or-nothing), whatever version made the dump. Caller must run migrations afterwards,
/// which upgrade the data of an older version.
pub async fn restore(pool: &PgPool, cfg: &DbConfig, user: &CurrentUser, file: &Path, safety_dir: &Path) -> AppResult<String> {
    validate(cfg, file).await?;
    tokio::fs::create_dir_all(safety_dir).await?;
    let safety = safety_dir.join(default_file_name("pre-restore"));
    let safety_info = backup(cfg, &safety).await?;
    audit::log_pool(pool, Some(user.id), "RESTORE_START", "database", None, json!({"file": file.display().to_string(), "safety_backup": safety_info.path})).await?;
    let not_changed = |e: AppError| AppError::Internal(format!("{e}. The database was NOT changed. A safety backup is at {}", safety_info.path));
    let script = safety.with_extension("sql");
    let wipe = safety.with_extension("wipe.sql");
    let mut c = command(cfg, "pg_restore");
    c.arg("--no-owner").arg("--no-privileges").arg("--file").arg(&script).arg(file);
    let loaded = async {
        run(c, "pg_restore").await?;
        tokio::fs::write(&wipe, WIPE_SQL).await?;
        let mut p = command(cfg, "psql");
        p.arg("--no-psqlrc").arg("--quiet").arg("--single-transaction").arg("--set=ON_ERROR_STOP=1")
            .arg("--file").arg(&wipe).arg("--file").arg(&script);
        run(p, "psql").await
    }
    .await;
    let _ = tokio::fs::remove_file(&script).await;
    let _ = tokio::fs::remove_file(&wipe).await;
    loaded.map_err(not_changed)?;
    // the audit row of a restore lives in the restored data from now on; an older backup may not have this user
    let known: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)").bind(user.id).fetch_one(pool).await?;
    audit::log_pool(pool, known.then_some(user.id), "RESTORE", "database", None, json!({"file": file.display().to_string(), "safety_backup": safety_info.path})).await?;
    Ok(safety_info.path)
}

/// Runs an automatic backup when enabled and due; keeps the newest `keep_last` auto backups.
pub async fn run_auto_if_due(pool: &PgPool, cfg: &DbConfig, fallback_dir: &Path) -> AppResult<Option<BackupInfo>> {
    let s: BackupSettings = settings::get(pool, "backup").await?;
    if !s.auto_enabled {
        return Ok(None);
    }
    let interval = chrono::Duration::hours(s.interval_hours.max(1));
    if s.last_backup_at.is_some_and(|t| Utc::now() - t < interval) {
        return Ok(None);
    }
    let dir = s.directory.as_deref().filter(|d| !d.is_empty()).map(PathBuf::from).unwrap_or_else(|| fallback_dir.to_path_buf());
    let info = backup(cfg, &dir.join(default_file_name("auto"))).await?;
    settings::update(pool, "backup", &json!({"last_backup_at": info.created_at})).await?;
    audit::log_pool(pool, None, "AUTO_BACKUP", "database", None, json!({"path": info.path})).await?;
    prune(&dir, s.keep_last.max(1)).await?;
    Ok(Some(info))
}

async fn prune(dir: &Path, keep: usize) -> AppResult<()> {
    let mut files = Vec::new();
    let mut rd = tokio::fs::read_dir(dir).await?;
    while let Some(e) = rd.next_entry().await? {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with("auto-") && name.ends_with(".wmsbak") {
            files.push(name);
        }
    }
    files.sort(); // timestamped names sort chronologically
    let n = files.len().saturating_sub(keep);
    for name in files.into_iter().take(n) {
        let _ = tokio::fs::remove_file(dir.join(name)).await;
    }
    Ok(())
}

pub async fn list_backups(dir: &Path) -> AppResult<serde_json::Value> {
    let mut out = Vec::new();
    if let Ok(mut rd) = tokio::fs::read_dir(dir).await {
        while let Some(e) = rd.next_entry().await? {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.ends_with(".wmsbak") {
                let md = e.metadata().await?;
                let modified: Option<chrono::DateTime<Utc>> = md.modified().ok().map(Into::into);
                out.push(json!({"name": name, "path": e.path().display().to_string(), "size_bytes": md.len(), "modified": modified}));
            }
        }
    }
    out.sort_by(|a, b| b["name"].as_str().cmp(&a["name"].as_str()));
    Ok(serde_json::Value::Array(out))
}
