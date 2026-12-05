//! Single RPC entry point used by both the Tauri command and the dev HTTP bridge.
//! Every call is authenticated and permission-checked here, in Rust; the UI is never trusted.

use std::path::PathBuf;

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
use crate::{audit, backup, catalog, kho, sample, settings};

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

        // danh mục (lists are needed by every screen)
        "danhmuc.products" => catalog::products(&pool).await?,
        "danhmuc.locations" => catalog::locations(&pool).await?,
        "danhmuc.employees" => catalog::employees(&pool).await?,
        "danhmuc.save_product" => { need!("danhmuc.sua"); catalog::save_product(&pool, u, p(params)?).await? }
        "danhmuc.save_location" => { need!("danhmuc.sua"); catalog::save_location(&pool, u, p(params)?).await? }
        "danhmuc.save_employee" => { need!("danhmuc.sua"); catalog::save_employee(&pool, u, p(params)?).await? }
        "danhmuc.delete" => {
            need!("danhmuc.xoa");
            #[derive(Deserialize)]
            struct D { kind: String, id: i64 }
            let d: D = p(params)?;
            catalog::delete(&pool, u, &d.kind, d.id).await?
        }
        "quyen.list" => { need!("he_thong"); catalog::role_permissions(&pool).await? }
        "quyen.save" => catalog::save_role_permissions(&pool, u, p(params)?).await?,

        // phiếu, ca, kiểm kê
        "kho.stock" => kho::stock(&pool, p(params)?).await?,
        "kho.post" => kho::post(&pool, u, p(params)?).await?,
        "ca.current" => kho::current_shift(&pool).await?,
        "ca.mo" => kho::open_shift(&pool, u).await?,
        "ca.list" => kho::shift_list(&pool, p(params)?).await?,
        "ca.ket" => {
            #[derive(Deserialize)]
            struct C { shift_id: i64 }
            kho::close_shift(&pool, u, p::<C>(params)?.shift_id).await?
        }
        "khu.nhan_vien" => kho::set_area_staff(&pool, u, p(params)?).await?,
        "kiemke.tra_kho" => {
            #[derive(Deserialize)]
            struct C { khu_id: i64, #[serde(default)] counts: Vec<kho::CountInput> }
            let c: C = p(params)?;
            kho::return_area(&pool, u, c.khu_id, &c.counts).await?
        }
        "kiemke.ghi" => kho::stock_count(&pool, u, p(params)?).await?,
        "lichsu.list" => kho::movements(&pool, u, p(params)?).await?,

        // nhân viên đền hàng
        "denhang.list" => {
            need!("denhang");
            kho::compensation_list(&pool, params.get("da_dong").and_then(Value::as_bool).unwrap_or(false)).await?
        }
        "denhang.muc_phat" => { need!("denhang"); kho::set_penalty_amount(&pool, u, params.get("so_tien").unwrap_or(&Value::Null)).await? }
        "denhang.phat" => kho::penalties(&pool, u).await?,
        "denhang.add" => { need!("denhang"); kho::compensation_add(&pool, u, p(params)?).await? }
        "denhang.update" => { need!("denhang"); kho::compensation_update(&pool, u, p(params)?).await? }

        // báo cáo
        "baocao.ngay" => { need!("baocao.xem"); kho::report_daily(&pool, p(params)?).await? }
        "baocao.that_thoat" => { need!("baocao.that_thoat"); kho::report_losses(&pool, p(params)?).await? }
        "baocao.doi_chieu" => { need!("baocao.xem"); kho::report_reconcile(&pool, p(params)?).await? }
        "baocao.toan_ven" => { need!("he_thong"); kho::integrity(&pool).await? }

        // nhật ký
        "audit.list" => { need!("he_thong"); to_json(audit::audit_logs(&pool, &lp()?).await?)? }
        "logins.list" => { need!("he_thong"); to_json(audit::login_history(&pool, &lp()?).await?)? }

        // settings & system
        "settings.get" => settings::all(&pool).await?,
        "settings.update" => {
            need!("he_thong");
            #[derive(Deserialize)]
            struct S { key: String, value: Value }
            let s: S = p(params)?;
            settings::update(&pool, &s.key, &s.value).await?;
            audit::log_pool(&pool, Some(user.id), "UPDATE", "setting", Some(s.key.clone()), s.value).await?;
            ok()
        }
        "backup.create" => {
            need!("he_thong");
            let target = match params.get("path").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                Some(p) => PathBuf::from(p),
                None => ctx.backup_dir.join(backup::default_file_name("manual")),
            };
            to_json(backup::backup_cmd(&pool, &ctx.db, u, &target).await?)?
        }
        "backup.list" => {
            need!("he_thong");
            let s: settings::BackupSettings = settings::get(&pool, "backup").await?;
            let dir = s.directory.filter(|d| !d.is_empty()).map(PathBuf::from).unwrap_or_else(|| ctx.backup_dir.clone());
            json!({"directory": dir.display().to_string(), "default_directory": ctx.backup_dir.display().to_string(), "files": backup::list_backups(&dir).await?})
        }
        "backup.validate" => { need!("he_thong"); json!({"tables": backup::validate(&ctx.db, &path_param(params, "path")?).await?}) }
        "backup.restore" => {
            need!("he_thong");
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
        "system.sample_data" => { need!("he_thong"); sample::load(&pool, u).await?; json!({"password": sample::SAMPLE_PASSWORD}) }
        _ => return Err(validation(format!("Unknown method '{method}'"))),
    };
    Ok(out)
}
