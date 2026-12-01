//! DEVELOPMENT ONLY: exposes the same RPC as the desktop app over HTTP on 127.0.0.1 so the
//! React UI can run in a normal browser (`npm run dev:web`) and be tested with Playwright.
//! Not shipped in the installer (requires the `dev-server` feature).

use std::sync::Arc;

use axum::{extract::State, http::StatusCode, routing::post, Json, Router};
use serde::Deserialize;
use serde_json::Value;
use wms_core::db::{self, DbConfig};

#[derive(Deserialize)]
struct Rpc {
    method: String,
    #[serde(default)]
    params: Value,
}

async fn rpc(State(ctx): State<Arc<wms_core::Ctx>>, Json(req): Json<Rpc>) -> (StatusCode, Json<Value>) {
    match wms_core::dispatch(&ctx, &req.method, req.params).await {
        Ok(v) => (StatusCode::OK, Json(v)),
        Err(e) => (StatusCode::BAD_REQUEST, Json(serde_json::to_value(e.body()).unwrap_or_default())),
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber_init();
    let url = std::env::var("WMS_DATABASE_URL").map_err(|_| "set WMS_DATABASE_URL")?;
    let cfg = DbConfig::from_url(&url)?;
    let pool = db::connect(&cfg).await?;
    db::migrate(&pool).await?;
    let backup_dir = std::env::temp_dir().join("wms-dev-backups");
    let ctx = Arc::new(wms_core::Ctx::new(pool, cfg, backup_dir));
    let app = Router::new().route("/rpc", post(rpc)).with_state(ctx);
    let port = std::env::var("WMS_DEV_PORT").unwrap_or_else(|_| "8787".into());
    let listener = tokio::net::TcpListener::bind(format!("127.0.0.1:{port}")).await?;
    println!("WMS dev RPC listening on http://127.0.0.1:{port}/rpc");
    axum::serve(listener, app).await?;
    Ok(())
}

fn tracing_subscriber_init() {}
