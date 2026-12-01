//! Tauri desktop shell. All business logic lives in `wms-core`; this crate only
//! wires the database connection, the `rpc` command and Windows-specific setup.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use tauri::{Manager, State};
use tokio::sync::RwLock;
use wms_core::{db, AppError, Ctx};

#[derive(Clone, Serialize)]
struct ShellError {
    code: &'static str,
    message: String,
}

impl From<AppError> for ShellError {
    fn from(e: AppError) -> Self {
        let b = e.body();
        ShellError { code: b.code, message: b.message }
    }
}

#[derive(Default)]
struct AppState {
    ctx: RwLock<Option<Arc<Ctx>>>,
    startup_error: RwLock<Option<ShellError>>,
}

struct Paths {
    data_dir: PathBuf,
    resource_dir: Option<PathBuf>,
}

impl Paths {
    fn config_file(&self) -> PathBuf {
        self.data_dir.join("config").join("database.json")
    }
    fn backup_dir(&self) -> PathBuf {
        self.data_dir.join("backups")
    }
    fn log_dir(&self) -> PathBuf {
        self.data_dir.join("logs")
    }
}

/// Data lives outside the install directory so updates/uninstall keep it.
fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("WMS_DATA_DIR") {
        return PathBuf::from(d);
    }
    let base = std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("WarehouseManagement")
}

async fn start(state: &AppState, paths: &Paths) {
    let result = async {
        let cfg_file = paths.config_file();
        if std::env::var_os("WMS_DATABASE_URL").is_none() && !cfg_file.exists() {
            return Err(ShellError {
                code: "NOT_CONFIGURED",
                message: format!("Database is not configured ({} is missing)", cfg_file.display()),
            });
        }
        let cfg = db::DbConfig::load(&cfg_file)?;
        let pool = db::connect(&cfg).await?;
        db::migrate(&pool).await?;
        tracing::info!(db = %cfg, "database ready");
        Ok(Arc::new(Ctx::new(pool, cfg, paths.backup_dir())))
    }
    .await;
    match result {
        Ok(ctx) => {
            if let Some(old) = state.ctx.write().await.replace(ctx) {
                old.pool().await.close().await;
            }
            *state.startup_error.write().await = None;
        }
        Err(e) => {
            tracing::error!(code = e.code, message = %e.message, "startup failed");
            *state.startup_error.write().await = Some(e);
        }
    }
}

async fn not_ready(state: &AppState) -> ShellError {
    state.startup_error.read().await.clone().unwrap_or(ShellError {
        code: "STARTING",
        message: "The application is still connecting to the database".into(),
    })
}

#[tauri::command]
async fn rpc(state: State<'_, AppState>, method: String, params: Value) -> Result<Value, ShellError> {
    let ctx = state.ctx.read().await.clone();
    let Some(ctx) = ctx else { return Err(not_ready(&state).await) };
    Ok(wms_core::dispatch(&ctx, &method, params).await?)
}

#[derive(Serialize)]
struct ShellStatus {
    ready: bool,
    error: Option<ShellError>,
    data_dir: String,
    can_setup: bool,
}

#[tauri::command]
async fn shell_status(state: State<'_, AppState>, paths: State<'_, Paths>) -> Result<ShellStatus, ShellError> {
    Ok(ShellStatus {
        ready: state.ctx.read().await.is_some(),
        error: state.startup_error.read().await.clone(),
        data_dir: paths.data_dir.display().to_string(),
        can_setup: cfg!(windows) && setup_script(&paths).is_some(),
    })
}

#[tauri::command]
async fn shell_retry(state: State<'_, AppState>, paths: State<'_, Paths>) -> Result<ShellStatus, ShellError> {
    start(&state, &paths).await;
    shell_status(state, paths).await
}

fn setup_script(paths: &Paths) -> Option<PathBuf> {
    let p = paths.resource_dir.as_ref()?.join("scripts").join("setup-postgres.ps1");
    p.exists().then_some(p)
}

/// Runs the bundled PostgreSQL setup script elevated (UAC prompt). Used when the
/// installer hook could not run (e.g. MSI install) or to repair a broken setup.
#[tauri::command]
async fn shell_setup_database(state: State<'_, AppState>, paths: State<'_, Paths>) -> Result<ShellStatus, ShellError> {
    let script = setup_script(&paths).ok_or(ShellError { code: "NOT_SUPPORTED", message: "Setup script is not bundled".into() })?;
    run_elevated_setup(&script, paths.resource_dir.as_deref().unwrap_or(Path::new(".")))
        .await
        .map_err(|m| ShellError { code: "SETUP_FAILED", message: m })?;
    start(&state, &paths).await;
    shell_status(state, paths).await
}

#[cfg(windows)]
async fn run_elevated_setup(script: &Path, resource_dir: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let inner = format!(
        "-NoProfile -ExecutionPolicy Bypass -File \"{}\" -PgSource \"{}\"",
        script.display(),
        resource_dir.join("pgsql").display()
    );
    // Single quotes are doubled inside the PowerShell string literal.
    let outer = format!(
        "$p = Start-Process -FilePath 'powershell.exe' -ArgumentList '{}' -Verb RunAs -Wait -PassThru; exit $p.ExitCode",
        inner.replace('\'', "''")
    );
    let status = tokio::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &outer])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .await
        .map_err(|e| format!("Cannot start PowerShell: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("Database setup failed (exit code {:?}). See C:\\ProgramData\\WarehouseManagement\\logs\\setup-postgres.log", status.code()))
    }
}

#[cfg(not(windows))]
async fn run_elevated_setup(_script: &Path, _resource_dir: &Path) -> Result<(), String> {
    Err("Automatic database setup is only available on Windows".into())
}

fn init_logging(dir: &Path) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_env("WMS_LOG").unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn"));
    if std::fs::create_dir_all(dir).is_ok() {
        let (writer, guard) = tracing_appender::non_blocking(tracing_appender::rolling::daily(dir, "app.log"));
        tracing_subscriber::fmt().with_env_filter(filter).with_writer(writer).with_ansi(false).init();
        Some(guard)
    } else {
        tracing_subscriber::fmt().with_env_filter(filter).init();
        None
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let data = data_dir();
    let _log_guard = init_logging(&data.join("logs"));
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .setup(move |app| {
            let paths = Paths { data_dir: data.clone(), resource_dir: app.path().resource_dir().ok() };
            tracing::info!(data_dir = %paths.data_dir.display(), logs = %paths.log_dir().display(), "starting");
            app.manage(paths);
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                start(&handle.state::<AppState>(), &handle.state::<Paths>()).await;
                // Automatic backups: checked every 30 minutes, the schedule itself is in settings.
                let mut tick = tokio::time::interval(Duration::from_secs(30 * 60));
                loop {
                    tick.tick().await;
                    let ctx = handle.state::<AppState>().ctx.read().await.clone();
                    if let Some(ctx) = ctx {
                        match wms_core::backup::run_auto_if_due(&ctx.pool().await, &ctx.db, &ctx.backup_dir).await {
                            Ok(Some(b)) => tracing::info!(file = %b.path, "automatic backup created"),
                            Ok(None) => {}
                            Err(e) => tracing::error!(error = %e, "automatic backup failed"),
                        }
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![rpc, shell_status, shell_retry, shell_setup_database])
        .build(tauri::generate_context!())
        .expect("error while building the application")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                let ctx = tauri::async_runtime::block_on(async { app.state::<AppState>().ctx.read().await.clone() });
                if let Some(ctx) = ctx {
                    tauri::async_runtime::block_on(async { ctx.pool().await.close().await });
                }
            }
        });
}
