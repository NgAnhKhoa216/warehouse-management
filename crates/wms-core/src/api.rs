//! Single RPC entry point used by both the Tauri command and the dev HTTP bridge.
//! Every call is authenticated and permission-checked here, in Rust; the UI is never trusted.

use std::path::PathBuf;

use chrono::NaiveDate;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use tokio::sync::RwLock;
use uuid::Uuid;

use crate::auth::{self, CurrentUser};
use crate::common::ListParams;
use crate::db::{self, DbConfig};
use crate::error::{validation, AppError, AppResult};
use crate::import_export::{self, Column};
use crate::{adjustments, audit, backup, issues, master, purchasing, receipts, reports, sample, settings, transfers, users};

pub struct Ctx {
    pool: RwLock<PgPool>,
    pub db: DbConfig,
    session: RwLock<Option<Uuid>>,
    /// Default folder for automatic and safety backups.
    pub backup_dir: PathBuf,
}

impl Ctx {
    pub fn new(pool: PgPool, db: DbConfig, backup_dir: PathBuf) -> Self {
        Ctx { pool: RwLock::new(pool), db, session: RwLock::new(None), backup_dir }
    }
    pub async fn pool(&self) -> PgPool {
        self.pool.read().await.clone()
    }
    /// Replaces the pool (after a restore, cached statements may reference dropped objects).
    pub async fn reconnect(&self) -> AppResult<()> {
        let new = db::connect(&self.db).await?;
        let old = std::mem::replace(&mut *self.pool.write().await, new);
        old.close().await;
        Ok(())
    }
    pub async fn current_user(&self) -> AppResult<CurrentUser> {
        let id = self.session.read().await.ok_or(AppError::Unauthorized)?;
        match auth::load_user(&self.pool().await, id).await? {
            Some(u) => Ok(u),
            None => {
                *self.session.write().await = None;
                Err(AppError::Unauthorized)
            }
        }
    }
}

fn p<T: DeserializeOwned>(v: &Value) -> AppResult<T> {
    Ok(serde_json::from_value(v.clone())?)
}

#[derive(Deserialize)]
struct IdParam {
    id: Uuid,
}

fn id(v: &Value) -> AppResult<Uuid> {
    Ok(p::<IdParam>(v)?.id)
}

fn path_param(v: &Value, key: &str) -> AppResult<PathBuf> {
    let s = v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
        .ok_or_else(|| validation(format!("{key} is required")))?;
    Ok(PathBuf::from(s))
}

fn ok() -> Value {
    json!({"ok": true})
}

fn to_json<T: serde::Serialize>(v: T) -> AppResult<Value> {
    Ok(serde_json::to_value(v)?)
}

pub async fn dispatch(ctx: &Ctx, method: &str, params: Value) -> AppResult<Value> {
    let result = dispatch_inner(ctx, method, &params).await;
    if let Err(e) = &result {
        if !matches!(e, AppError::Validation(_) | AppError::NotFound(_) | AppError::Unauthorized | AppError::InsufficientStock(_)) {
            tracing::warn!(method, error = %e, "rpc failed");
        }
    }
    result
}

async fn dispatch_inner(ctx: &Ctx, method: &str, params: &Value) -> AppResult<Value> {
    let pool = ctx.pool().await;
    // ---------------------------------------------------------- public
    match method {
        "app.status" => {
            let needs_setup = auth::needs_setup(&pool).await?;
            let user = ctx.current_user().await.ok();
            let company: Value = settings::get(&pool, "company").await?;
            return Ok(json!({"needs_setup": needs_setup, "user": user, "company": company, "version": env!("CARGO_PKG_VERSION")}));
        }
        "system.health" => return to_json(db::health(&pool).await?),
        "auth.setup" => {
            let u = auth::initial_setup(&pool, &p(params)?).await?;
            *ctx.session.write().await = Some(u.id);
            return to_json(u);
        }
        "auth.login" => {
            let u = auth::login(&pool, &p(params)?).await?;
            *ctx.session.write().await = Some(u.id);
            return to_json(u);
        }
        "auth.logout" => {
            if let Some(uid) = ctx.session.write().await.take() {
                audit::log_pool(&pool, Some(uid), "LOGOUT", "user", Some(uid.to_string()), json!({})).await?;
            }
            return Ok(ok());
        }
        _ => {}
    }

    // ---------------------------------------------------------- authenticated
    let user = ctx.current_user().await?;
    if user.must_change_password && !matches!(method, "auth.me" | "auth.change_password") {
        return Err(AppError::Forbidden("change your password first".into()));
    }
    let lp = || p::<ListParams>(params);
    let u = &user;
    macro_rules! need {
        ($perm:expr) => {
            user.require($perm)?
        };
    }

    let out: Value = match method {
        "auth.me" => to_json(&user)?,
        "auth.change_password" => { auth::change_password(&pool, u, &p(params)?).await?; ok() }

        "dashboard.get" => {
            need!("dashboard.view");
            let today: Option<NaiveDate> = params.get("today").and_then(|v| serde_json::from_value(v.clone()).ok());
            reports::dashboard(&pool, today).await?
        }

        // master data
        "categories.list" => { need!("products.view"); master::list_categories(&pool).await? }
        "categories.save" => { need!("products.manage"); json!({"id": master::save_category(&pool, u, p(params)?).await?}) }
        "categories.delete" => { need!("products.manage"); master::delete_category(&pool, u, id(params)?).await?; ok() }
        "warehouses.list" => { need!("warehouses.view"); master::list_warehouses(&pool).await? }
        "warehouses.save" => { need!("warehouses.manage"); json!({"id": master::save_warehouse(&pool, u, p(params)?).await?}) }
        "locations.list" => {
            need!("warehouses.view");
            let wid: Uuid = p::<Value>(params)?.get("warehouse_id").and_then(|v| serde_json::from_value(v.clone()).ok())
                .ok_or_else(|| validation("warehouse_id is required"))?;
            master::list_locations(&pool, wid).await?
        }
        "locations.save" => { need!("warehouses.manage"); json!({"id": master::save_location(&pool, u, p(params)?).await?}) }
        "suppliers.list" => { need!("suppliers.view"); to_json(master::list_suppliers(&pool, &lp()?).await?)? }
        "suppliers.get" => { need!("suppliers.view"); master::get_supplier(&pool, id(params)?).await? }
        "suppliers.save" => { need!("suppliers.manage"); json!({"id": master::save_supplier(&pool, u, p(params)?).await?}) }
        "suppliers.delete" => { need!("suppliers.manage"); master::delete_supplier(&pool, u, id(params)?).await?; ok() }
        "products.list" => { need!("products.view"); to_json(master::list_products(&pool, &lp()?).await?)? }
        "products.get" => { need!("products.view"); master::get_product(&pool, id(params)?).await? }
        "products.save" => { need!("products.manage"); json!({"id": master::save_product(&pool, u, p(params)?).await?}) }
        "products.delete" => { need!("products.delete"); master::delete_product(&pool, u, id(params)?).await?; ok() }
        "products.lookup" => {
            need!("products.view");
            #[derive(Deserialize)]
            struct L { term: String, warehouse_id: Option<Uuid> }
            let l: L = p(params)?;
            master::lookup_products(&pool, &l.term, l.warehouse_id).await?
        }
        "products.import" => {
            need!("products.manage");
            let dry = params.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
            to_json(import_export::import_products(&pool, u, &path_param(params, "path")?, dry).await?)?
        }
        "products.template" => { need!("products.view"); import_export::write_product_template(&path_param(params, "path")?)?; ok() }

        // documents
        "receipts.list" => { need!("inventory.view"); to_json(receipts::list(&pool, &lp()?).await?)? }
        "receipts.get" => { need!("inventory.view"); receipts::get(&pool, id(params)?).await? }
        "receipts.save" => { need!("receipts.create"); json!({"id": receipts::save(&pool, u, p(params)?).await?}) }
        "receipts.post" => { need!("receipts.post"); receipts::post(&pool, u, id(params)?).await?; ok() }
        "receipts.cancel" => { need!("receipts.create"); receipts::cancel(&pool, u, id(params)?).await?; ok() }
        "issues.list" => { need!("inventory.view"); to_json(issues::list(&pool, &lp()?).await?)? }
        "issues.get" => { need!("inventory.view"); issues::get(&pool, id(params)?).await? }
        "issues.save" => { need!("issues.create"); json!({"id": issues::save(&pool, u, p(params)?).await?}) }
        "issues.post" => { need!("issues.post"); issues::post(&pool, u, id(params)?).await?; ok() }
        "issues.cancel" => { need!("issues.create"); issues::cancel(&pool, u, id(params)?).await?; ok() }
        "transfers.list" => { need!("inventory.view"); to_json(transfers::list(&pool, &lp()?).await?)? }
        "transfers.get" => { need!("inventory.view"); transfers::get(&pool, id(params)?).await? }
        "transfers.save" => { need!("transfers.create"); json!({"id": transfers::save(&pool, u, p(params)?).await?}) }
        "transfers.post" => { need!("transfers.post"); transfers::post(&pool, u, id(params)?).await?; ok() }
        "transfers.cancel" => { need!("transfers.create"); transfers::cancel(&pool, u, id(params)?).await?; ok() }
        "adjustments.list" => { need!("inventory.view"); to_json(adjustments::list(&pool, &lp()?).await?)? }
        "adjustments.get" => { need!("inventory.view"); adjustments::get(&pool, id(params)?).await? }
        "adjustments.save" => { need!("adjustments.create"); json!({"id": adjustments::save(&pool, u, p(params)?).await?}) }
        "adjustments.post" => { need!("adjustments.post"); adjustments::post(&pool, u, id(params)?).await?; ok() }
        "adjustments.cancel" => { need!("adjustments.create"); adjustments::cancel(&pool, u, id(params)?).await?; ok() }
        "counts.list" => { need!("inventory.view"); to_json(adjustments::count_list(&pool, &lp()?).await?)? }
        "counts.get" => { need!("inventory.view"); adjustments::count_get(&pool, id(params)?).await? }
        "counts.create" => { need!("counts.manage"); json!({"id": adjustments::count_create(&pool, u, p(params)?).await?}) }
        "counts.record" => {
            need!("counts.manage");
            #[derive(Deserialize)]
            struct R { id: Uuid, entries: Vec<adjustments::CountEntry> }
            let r: R = p(params)?;
            adjustments::count_record(&pool, u, r.id, r.entries).await?;
            ok()
        }
        "counts.post" => { need!("counts.post"); json!({"adjustment_id": adjustments::count_post(&pool, u, id(params)?).await?}) }
        "counts.cancel" => { need!("counts.manage"); adjustments::count_cancel(&pool, u, id(params)?).await?; ok() }

        // purchasing
        "po.list" => { need!("po.view"); to_json(purchasing::list(&pool, &lp()?).await?)? }
        "po.get" => { need!("po.view"); purchasing::get(&pool, id(params)?).await? }
        "po.save" => { need!("po.manage"); json!({"id": purchasing::save(&pool, u, p(params)?).await?}) }
        "po.submit" | "po.reopen" => { need!("po.manage"); purchasing::set_status(&pool, u, id(params)?, &method[3..]).await?; ok() }
        "po.approve" | "po.cancel" | "po.close" => { need!("po.approve"); purchasing::set_status(&pool, u, id(params)?, &method[3..]).await?; ok() }
        "po.create_receipt" => {
            need!("receipts.create");
            #[derive(Deserialize)]
            struct R { id: Uuid, receipt_date: NaiveDate }
            let r: R = p(params)?;
            json!({"id": purchasing::create_receipt(&pool, u, r.id, r.receipt_date).await?})
        }

        // inventory & reports
        "inventory.balances" => {
            need!("inventory.view");
            let group = params.get("group").and_then(Value::as_str).unwrap_or("product").to_string();
            to_json(reports::stock_balance(&pool, &lp()?, &group).await?)?
        }
        "inventory.movements" => { need!("inventory.view"); to_json(reports::movements(&pool, &lp()?).await?)? }
        "reports.valuation" => { need!("reports.view"); to_json(reports::valuation(&pool, &lp()?).await?)? }
        "reports.movements" => { need!("reports.view"); to_json(reports::movements(&pool, &lp()?).await?)? }
        "reports.documents" => {
            need!("reports.view");
            let kind = params.get("kind").and_then(Value::as_str).unwrap_or("").to_string();
            to_json(reports::document_lines(&pool, &lp()?, &kind).await?)?
        }
        "reports.alerts" => {
            need!("reports.view");
            let kind = params.get("kind").and_then(Value::as_str).unwrap_or("low").to_string();
            to_json(reports::stock_alerts(&pool, &lp()?, &kind).await?)?
        }
        "reports.lots" => {
            need!("inventory.view");
            let days = params.get("days").and_then(Value::as_i64);
            to_json(reports::lots_expiry(&pool, &lp()?, days, None).await?)?
        }
        "reports.integrity" => { need!("reports.view"); reports::integrity_check(&pool).await? }
        "export.run" => {
            #[derive(Deserialize)]
            struct E { method: String, params: Value, columns: Vec<Column>, path: String }
            let e: E = p(params)?;
            let exportable = e.method.ends_with(".list") || e.method.starts_with("reports.") || e.method.starts_with("inventory.");
            if !exportable || e.method == "reports.integrity" {
                return Err(validation("This data cannot be exported"));
            }
            let mut inner = e.params.clone();
            if !inner.is_object() { inner = json!({}); }
            inner["all"] = json!(true);
            let data = Box::pin(dispatch_inner(ctx, &e.method, &inner)).await?;
            let rows = data.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
            let n = import_export::write_rows(std::path::Path::new(&e.path), &e.columns, &rows)?;
            audit::log_pool(&pool, Some(user.id), "EXPORT", "report", Some(e.method.clone()), json!({"rows": n, "path": e.path})).await?;
            json!({"rows": n, "path": e.path})
        }

        // users & security
        "users.list" => { need!("users.manage"); to_json(users::list(&pool, &lp()?).await?)? }
        "users.save" => { need!("users.manage"); json!({"id": users::save(&pool, u, p(params)?).await?}) }
        "users.reset_password" => {
            need!("users.manage");
            #[derive(Deserialize)]
            struct R { id: Uuid, password: String }
            let r: R = p(params)?;
            users::reset_password(&pool, u, r.id, &r.password).await?;
            ok()
        }
        "roles.list" => { need!("users.manage"); users::roles(&pool).await? }
        "roles.save" => { need!("users.manage"); json!({"id": users::save_role(&pool, u, p(params)?).await?}) }
        "audit.list" => { need!("audit.view"); to_json(reports::audit_logs(&pool, &lp()?).await?)? }
        "logins.list" => { need!("audit.view"); to_json(reports::login_history(&pool, &lp()?).await?)? }

        // settings & system
        "settings.get" => settings::all(&pool).await?,
        "settings.update" => {
            need!("settings.manage");
            #[derive(Deserialize)]
            struct S { key: String, value: Value }
            let s: S = p(params)?;
            settings::update(&pool, &s.key, &s.value).await?;
            audit::log_pool(&pool, Some(user.id), "UPDATE", "setting", Some(s.key.clone()), s.value).await?;
            ok()
        }
        "backup.create" => {
            need!("backup.manage");
            let target = match params.get("path").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                Some(p) => PathBuf::from(p),
                None => ctx.backup_dir.join(backup::default_file_name("manual")),
            };
            to_json(backup::backup_cmd(&pool, &ctx.db, u, &target).await?)?
        }
        "backup.list" => {
            need!("backup.manage");
            let s: settings::BackupSettings = settings::get(&pool, "backup").await?;
            let dir = s.directory.filter(|d| !d.is_empty()).map(PathBuf::from).unwrap_or_else(|| ctx.backup_dir.clone());
            json!({"directory": dir.display().to_string(), "default_directory": ctx.backup_dir.display().to_string(), "files": backup::list_backups(&dir).await?})
        }
        "backup.validate" => { need!("backup.manage"); json!({"tables": backup::validate(&ctx.db, &path_param(params, "path")?).await?}) }
        "backup.restore" => {
            need!("backup.manage");
            if params.get("confirm").and_then(Value::as_str) != Some("RESTORE") {
                return Err(validation("Type RESTORE to confirm"));
            }
            let safety = backup::restore(&pool, &ctx.db, u, &path_param(params, "path")?, &ctx.backup_dir).await?;
            ctx.reconnect().await?;
            db::migrate(&ctx.pool().await).await?;
            // the restored database may not contain the current user
            if auth::load_user(&ctx.pool().await, user.id).await?.is_none() {
                *ctx.session.write().await = None;
            }
            json!({"safety_backup": safety})
        }
        "system.sample_data" => { need!("settings.manage"); sample::load(&pool, u).await?; ok() }
        _ => return Err(validation(format!("Unknown method '{method}'"))),
    };
    Ok(out)
}
