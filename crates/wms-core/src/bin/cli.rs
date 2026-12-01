//! Maintenance CLI (used by the installer and by administrators):
//!   wms-cli migrate                 apply database migrations
//!   wms-cli health                  check the database connection
//!   wms-cli backup <file>           pg_dump to a file
//!   wms-cli validate <file>         check a backup file
//!   wms-cli integrity               ledger vs balance reconciliation
//! Connection: WMS_DATABASE_URL, or --config <database.json>.

use std::path::PathBuf;

use wms_core::db::{self, DbConfig};

fn default_config() -> PathBuf {
    std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/etc"))
        .join("WarehouseManagement")
        .join("config")
        .join("database.json")
}

#[tokio::main]
async fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut config = default_config();
    if let Some(i) = args.iter().position(|a| a == "--config") {
        if i + 1 < args.len() {
            config = PathBuf::from(args.remove(i + 1));
            args.remove(i);
        }
    }
    if let Err(e) = run(&args, &config).await {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

async fn run(args: &[String], config: &std::path::Path) -> wms_core::AppResult<()> {
    let cfg = DbConfig::load(config)?;
    match args.first().map(String::as_str) {
        Some("migrate") => {
            let pool = db::connect(&cfg).await?;
            db::migrate(&pool).await?;
            println!("migrations applied ({cfg})");
        }
        Some("health") => {
            let pool = db::connect(&cfg).await?;
            println!("{}", serde_json::to_string_pretty(&db::health(&pool).await?).unwrap_or_default());
        }
        Some("backup") => {
            let file = args.get(1).ok_or_else(|| wms_core::error::validation("usage: backup <file>"))?;
            let info = wms_core::backup::backup(&cfg, std::path::Path::new(file)).await?;
            println!("{}", serde_json::to_string_pretty(&info).unwrap_or_default());
        }
        Some("validate") => {
            let file = args.get(1).ok_or_else(|| wms_core::error::validation("usage: validate <file>"))?;
            let n = wms_core::backup::validate(&cfg, std::path::Path::new(file)).await?;
            println!("valid backup, {n} tables");
        }
        Some("integrity") => {
            let pool = db::connect(&cfg).await?;
            let r = wms_core::reports::integrity_check(&pool).await?;
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
            if r["ok"] != serde_json::Value::Bool(true) {
                std::process::exit(2);
            }
        }
        _ => {
            eprintln!("usage: wms-cli [--config database.json] <migrate|health|backup FILE|validate FILE|integrity>");
            std::process::exit(64);
        }
    }
    Ok(())
}
