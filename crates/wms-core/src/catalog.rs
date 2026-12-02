//! Danh mục: products, locations (kho tổng + khu/lầu) and employees with their login accounts.

use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::audit;
use crate::auth::{hash_password, CurrentUser};
use crate::error::{validation, AppError, AppResult};

fn text(field: &str, v: &str, max: usize) -> AppResult<String> {
    let t = v.trim();
    if t.is_empty() {
        return Err(validation(format!("{field} không được để trống")));
    }
    if t.chars().count() > max {
        return Err(validation(format!("{field} quá dài (tối đa {max} ký tự)")));
    }
    Ok(t.to_string())
}

pub async fn products(pool: &PgPool) -> AppResult<Value> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t ORDER BY t.dang_hoat_dong DESC, t.ma_hang), '[]') FROM
           (SELECT id, ma_hang, ten_hang, don_vi_tinh, dang_hoat_dong FROM products) t",
    )
    .fetch_one(pool)
    .await?)
}

#[derive(Deserialize)]
pub struct ProductInput {
    #[serde(default)]
    pub id: Option<i64>,
    pub ma_hang: String,
    pub ten_hang: String,
    #[serde(default)]
    pub don_vi_tinh: Option<String>,
    #[serde(default)]
    pub dang_hoat_dong: Option<bool>,
}

pub async fn save_product(pool: &PgPool, user: &CurrentUser, p: ProductInput) -> AppResult<Value> {
    let ma = text("Mã hàng", &p.ma_hang, 50)?.to_uppercase();
    let ten = text("Tên hàng", &p.ten_hang, 200)?;
    let dvt = text("Đơn vị tính", p.don_vi_tinh.as_deref().unwrap_or("cái"), 20)?;
    let dup: Option<i64> = sqlx::query_scalar("SELECT id FROM products WHERE lower(ma_hang) = lower($1) AND id IS DISTINCT FROM $2")
        .bind(&ma)
        .bind(p.id)
        .fetch_optional(pool)
        .await?;
    if dup.is_some() {
        return Err(AppError::Conflict("Mã hàng đã tồn tại".into()));
    }
    let id: i64 = match p.id {
        Some(id) => sqlx::query_scalar(
            "UPDATE products SET ma_hang=$2, ten_hang=$3, don_vi_tinh=$4, dang_hoat_dong=COALESCE($5, dang_hoat_dong) WHERE id=$1 RETURNING id",
        )
        .bind(id)
        .bind(&ma)
        .bind(&ten)
        .bind(&dvt)
        .bind(p.dang_hoat_dong)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| AppError::NotFound("Sản phẩm".into()))?,
        None => sqlx::query_scalar("INSERT INTO products (ma_hang, ten_hang, don_vi_tinh) VALUES ($1,$2,$3) RETURNING id")
            .bind(&ma)
            .bind(&ten)
            .bind(&dvt)
            .fetch_one(pool)
            .await?,
    };
    audit::log_pool(pool, Some(user.id), "SAVE", "product", Some(id.to_string()), json!({"ma_hang": ma, "ten_hang": ten, "dang_hoat_dong": p.dang_hoat_dong})).await?;
    Ok(json!({"id": id}))
}

pub async fn locations(pool: &PgPool) -> AppResult<Value> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t ORDER BY (t.loai <> 'KHO_TONG'), t.ten), '[]') FROM
           (SELECT id, ten, loai, cho_phep_ton_am, dang_hoat_dong FROM locations) t",
    )
    .fetch_one(pool)
    .await?)
}

#[derive(Deserialize)]
pub struct LocationInput {
    #[serde(default)]
    pub id: Option<i64>,
    pub ten: String,
    #[serde(default)]
    pub cho_phep_ton_am: bool,
    #[serde(default)]
    pub dang_hoat_dong: Option<bool>,
    /// Only on create: KHU_LAU (default) or CHI_NHANH (another branch we borrow from / lend to).
    #[serde(default)]
    pub loai: Option<String>,
}

pub async fn save_location(pool: &PgPool, user: &CurrentUser, l: LocationInput) -> AppResult<Value> {
    let ten = text("Tên khu/lầu", &l.ten, 100)?;
    let dup: Option<i64> = sqlx::query_scalar("SELECT id FROM locations WHERE lower(ten) = lower($1) AND id IS DISTINCT FROM $2")
        .bind(&ten)
        .bind(l.id)
        .fetch_optional(pool)
        .await?;
    if dup.is_some() {
        return Err(AppError::Conflict("Tên khu/lầu đã tồn tại".into()));
    }
    let id: i64 = match l.id {
        Some(id) => {
            let loai: String = sqlx::query_scalar("SELECT loai FROM locations WHERE id = $1")
                .bind(id)
                .fetch_optional(pool)
                .await?
                .ok_or_else(|| AppError::NotFound("Khu/lầu".into()))?;
            if l.dang_hoat_dong == Some(false) {
                if loai == "KHO_TONG" {
                    return Err(validation("Không thể ngưng kho tổng"));
                }
                let open: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM shifts WHERE khu_id = $1 AND NOT da_chot)")
                    .bind(id)
                    .fetch_one(pool)
                    .await?;
                if open {
                    return Err(AppError::Conflict("Khu đang có ca chưa kết, không thể ngưng".into()));
                }
            }
            sqlx::query("UPDATE locations SET ten=$2, cho_phep_ton_am=$3, dang_hoat_dong=COALESCE($4, dang_hoat_dong) WHERE id=$1")
                .bind(id)
                .bind(&ten)
                .bind(l.cho_phep_ton_am)
                .bind(l.dang_hoat_dong)
                .execute(pool)
                .await?;
            id
        }
        None => sqlx::query_scalar("INSERT INTO locations (ten, loai, cho_phep_ton_am) VALUES ($1, $2, $3) RETURNING id")
            .bind(&ten)
            .bind(match l.loai.as_deref() {
                None | Some("KHU_LAU") => "KHU_LAU",
                Some("CHI_NHANH") => "CHI_NHANH",
                Some(_) => return Err(validation("Loại vị trí không hợp lệ")),
            })
            .bind(l.cho_phep_ton_am)
            .fetch_one(pool)
            .await?,
    };
    audit::log_pool(pool, Some(user.id), "SAVE", "location", Some(id.to_string()), json!({"ten": ten, "cho_phep_ton_am": l.cho_phep_ton_am, "dang_hoat_dong": l.dang_hoat_dong})).await?;
    Ok(json!({"id": id}))
}

pub async fn employees(pool: &PgPool) -> AppResult<Value> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t ORDER BY t.dang_hoat_dong DESC, t.ma_nv), '[]') FROM (
           SELECT e.id, e.ma_nv, e.ten, e.dang_hoat_dong, e.khu_id, u.username, r.code AS role
           FROM employees e
           LEFT JOIN users u ON u.employee_id = e.id
           LEFT JOIN LATERAL (SELECT r.code FROM user_roles ur JOIN roles r ON r.id = ur.role_id
                              WHERE ur.user_id = u.id ORDER BY r.code LIMIT 1) r ON true) t",
    )
    .fetch_one(pool)
    .await?)
}

pub const ROLES: &[&str] = &["ADMIN", "THU_KHO", "QUAN_LY", "NHAN_VIEN"];

#[derive(Deserialize)]
pub struct EmployeeInput {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub ma_nv: Option<String>,
    pub ten: String,
    #[serde(default)]
    pub dang_hoat_dong: Option<bool>,
    /// Creates a login for an employee that has none.
    #[serde(default)]
    pub username: Option<String>,
    /// New account password, or a reset for an existing account. Users must change it at next login.
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
}

async fn active_admins_excluding(tx: &mut sqlx::PgConnection, user_id: Uuid) -> AppResult<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM users u JOIN user_roles ur ON ur.user_id = u.id JOIN roles r ON r.id = ur.role_id
         WHERE r.code = 'ADMIN' AND u.is_active AND u.id <> $1",
    )
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await?)
}

pub async fn save_employee(pool: &PgPool, user: &CurrentUser, e: EmployeeInput) -> AppResult<Value> {
    let ten = text("Họ tên", &e.ten, 100)?;
    let role = e.role.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(r) = role {
        if !ROLES.contains(&r) {
            return Err(validation(format!("Vai trò không hợp lệ: {r}")));
        }
        // managers given "danhmuc.sua" must not be able to create administrators
        if r == "ADMIN" && !user.has("he_thong") {
            return Err(AppError::Forbidden("he_thong".into()));
        }
    }
    let password = e.password.as_deref().filter(|s| !s.is_empty());
    let hash = password.map(hash_password).transpose()?;
    let mut tx = pool.begin().await?;
    let id: i64 = match e.id {
        None => {
            let ma = text("Mã nhân viên", e.ma_nv.as_deref().unwrap_or(""), 30)?.to_uppercase();
            let dup: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM employees WHERE lower(ma_nv) = lower($1))")
                .bind(&ma)
                .fetch_one(&mut *tx)
                .await?;
            if dup {
                return Err(AppError::Conflict("Mã nhân viên đã tồn tại".into()));
            }
            sqlx::query_scalar("INSERT INTO employees (ma_nv, ten) VALUES ($1,$2) RETURNING id")
                .bind(&ma)
                .bind(&ten)
                .fetch_one(&mut *tx)
                .await?
        }
        Some(id) => {
            sqlx::query("UPDATE employees SET ten=$2, dang_hoat_dong=COALESCE($3, dang_hoat_dong) WHERE id=$1")
                .bind(id)
                .bind(&ten)
                .bind(e.dang_hoat_dong)
                .execute(&mut *tx)
                .await?;
            id
        }
    };
    let account: Option<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE employee_id = $1").bind(id).fetch_optional(&mut *tx).await?;
    let username = e.username.as_deref().map(str::trim).filter(|s| !s.is_empty());
    match (account, username) {
        (None, Some(un)) => {
            if un.len() < 3 {
                return Err(validation("Tên đăng nhập phải có ít nhất 3 ký tự"));
            }
            let hash = hash.ok_or_else(|| validation("Nhập mật khẩu cho tài khoản mới"))?;
            let taken: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE lower(username) = lower($1))")
                .bind(un)
                .fetch_one(&mut *tx)
                .await?;
            if taken {
                return Err(AppError::Conflict("Tên đăng nhập đã tồn tại".into()));
            }
            let uid: Uuid = sqlx::query_scalar(
                "INSERT INTO users (username, full_name, password_hash, must_change_password, employee_id) VALUES ($1,$2,$3,true,$4) RETURNING id",
            )
            .bind(un)
            .bind(&ten)
            .bind(hash)
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            sqlx::query("INSERT INTO user_roles (user_id, role_id) SELECT $1, id FROM roles WHERE code = $2")
                .bind(uid)
                .bind(role.unwrap_or("NHAN_VIEN"))
                .execute(&mut *tx)
                .await?;
        }
        (Some(uid), _) => {
            let active = e.dang_hoat_dong.unwrap_or(true);
            let is_admin: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = $1 AND r.code = 'ADMIN')",
            )
            .bind(uid)
            .fetch_one(&mut *tx)
            .await?;
            if is_admin && !user.has("he_thong") {
                return Err(AppError::Forbidden("he_thong".into()));
            }
            let loses_admin = is_admin && (!active || role.is_some_and(|r| r != "ADMIN"));
            if loses_admin && active_admins_excluding(&mut tx, uid).await? == 0 {
                return Err(validation("Phải còn ít nhất một quản trị viên đang hoạt động"));
            }
            sqlx::query("UPDATE users SET full_name=$2, is_active=$3, updated_at=now() WHERE id=$1")
                .bind(uid)
                .bind(&ten)
                .bind(active)
                .execute(&mut *tx)
                .await?;
            if let Some(r) = role {
                sqlx::query("DELETE FROM user_roles WHERE user_id = $1").bind(uid).execute(&mut *tx).await?;
                sqlx::query("INSERT INTO user_roles (user_id, role_id) SELECT $1, id FROM roles WHERE code = $2")
                    .bind(uid)
                    .bind(r)
                    .execute(&mut *tx)
                    .await?;
            }
            if let Some(h) = hash {
                sqlx::query("UPDATE users SET password_hash=$2, must_change_password=true, failed_login_count=0, locked_until=NULL WHERE id=$1")
                    .bind(uid)
                    .bind(h)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        (None, None) => {}
    }
    audit::log(
        &mut tx,
        Some(user.id),
        "SAVE",
        "employee",
        Some(id.to_string()),
        json!({"ten": ten, "dang_hoat_dong": e.dang_hoat_dong, "role": role, "password_set": password.is_some()}),
    )
    .await?;
    tx.commit().await?;
    Ok(json!({"id": id}))
}

// ==================================================================== delete

/// Deletes a catalog entry that was never used. Anything with vouchers, shifts or compensations is kept
/// (the history must stay complete) and the user is told to use "Ngưng" instead.
pub async fn delete(pool: &PgPool, user: &CurrentUser, kind: &str, id: i64) -> AppResult<Value> {
    let mut tx = pool.begin().await?;
    let (label, name): (&str, Option<String>) = match kind {
        "product" => ("sản phẩm", sqlx::query_scalar("SELECT ten_hang FROM products WHERE id = $1").bind(id).fetch_optional(&mut *tx).await?),
        "location" => {
            let row: Option<(String, String)> = sqlx::query_as("SELECT ten, loai FROM locations WHERE id = $1").bind(id).fetch_optional(&mut *tx).await?;
            if row.as_ref().is_some_and(|(_, loai)| loai == "KHO_TONG") {
                return Err(validation("Không xoá được kho tổng"));
            }
            ("khu/chi nhánh", row.map(|(t, _)| t))
        }
        "employee" => {
            let acc: Option<(Uuid, bool)> = sqlx::query_as(
                "SELECT u.id, EXISTS (SELECT 1 FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = u.id AND r.code = 'ADMIN')
                 FROM users u WHERE u.employee_id = $1",
            )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some((uid, is_admin)) = acc {
                if uid == user.id {
                    return Err(validation("Không thể xoá tài khoản đang đăng nhập"));
                }
                if is_admin && !user.has("he_thong") {
                    return Err(AppError::Forbidden("he_thong".into()));
                }
                if is_admin && active_admins_excluding(&mut tx, uid).await? == 0 {
                    return Err(validation("Phải còn ít nhất một quản trị viên đang hoạt động"));
                }
            }
            ("nhân viên", sqlx::query_scalar("SELECT ten FROM employees WHERE id = $1").bind(id).fetch_optional(&mut *tx).await?)
        }
        _ => return Err(validation("Loại danh mục không hợp lệ")),
    };
    let name = name.ok_or_else(|| AppError::NotFound(label.into()))?;
    let res: Result<(), sqlx::Error> = async {
        match kind {
            "product" => {
                sqlx::query("DELETE FROM stock_balances WHERE product_id = $1 AND so_luong = 0").bind(id).execute(&mut *tx).await?;
                sqlx::query("DELETE FROM products WHERE id = $1").bind(id).execute(&mut *tx).await?;
            }
            "location" => {
                sqlx::query("UPDATE employees SET khu_id = NULL WHERE khu_id = $1").bind(id).execute(&mut *tx).await?;
                sqlx::query("DELETE FROM stock_balances WHERE location_id = $1 AND so_luong = 0").bind(id).execute(&mut *tx).await?;
                sqlx::query("DELETE FROM locations WHERE id = $1").bind(id).execute(&mut *tx).await?;
            }
            _ => {
                let uid: Option<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE employee_id = $1").bind(id).fetch_optional(&mut *tx).await?;
                if let Some(uid) = uid {
                    sqlx::query("DELETE FROM users WHERE id = $1").bind(uid).execute(&mut *tx).await?;
                }
                sqlx::query("DELETE FROM employees WHERE id = $1").bind(id).execute(&mut *tx).await?;
            }
        }
        Ok(())
    }
    .await;
    match res {
        Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("23503") => {
            return Err(AppError::Conflict(format!("Không xoá được {label} “{name}” vì đã có phiếu, ca hoặc khoản đền hàng liên quan. Hãy dùng Ngưng.")));
        }
        Err(e) => return Err(e.into()),
        Ok(()) => {}
    }
    audit::log(&mut tx, Some(user.id), "DELETE", kind, Some(id.to_string()), json!({"ten": name})).await?;
    tx.commit().await?;
    Ok(json!({"ok": true}))
}

// ==================================================================== phân quyền

/// Every permission and which roles have it (Hệ thống → Phân quyền).
pub async fn role_permissions(pool: &PgPool) -> AppResult<Value> {
    Ok(sqlx::query_scalar(
        "SELECT jsonb_build_object(
           'permissions', (SELECT jsonb_agg(jsonb_build_object('code', code, 'module', module, 'description', description) ORDER BY module, code) FROM permissions),
           'roles', (SELECT jsonb_agg(jsonb_build_object('code', r.code, 'name', r.name,
                       'permissions', (SELECT COALESCE(jsonb_agg(rp.permission_code ORDER BY rp.permission_code), '[]') FROM role_permissions rp WHERE rp.role_id = r.id))
                     ORDER BY array_position(ARRAY['ADMIN','QUAN_LY','THU_KHO','NHAN_VIEN'], r.code)) FROM roles r))",
    )
    .fetch_one(pool)
    .await?)
}

#[derive(Deserialize)]
pub struct RolePermissions {
    pub role: String,
    pub permissions: Vec<String>,
}

/// Replaces the permissions of a non-admin role. "he_thong" stays with administrators only.
pub async fn save_role_permissions(pool: &PgPool, user: &CurrentUser, req: RolePermissions) -> AppResult<Value> {
    user.require("he_thong")?;
    if req.role == "ADMIN" || !ROLES.contains(&req.role.as_str()) {
        return Err(validation("Chỉ chỉnh quyền được cho Quản lý, Thủ kho và Nhân viên ca"));
    }
    if req.permissions.iter().any(|p| p == "he_thong") {
        return Err(validation("Quyền Hệ thống chỉ dành cho Quản trị"));
    }
    let mut tx = pool.begin().await?;
    let role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = $1").bind(&req.role).fetch_one(&mut *tx).await?;
    sqlx::query("DELETE FROM role_permissions WHERE role_id = $1").bind(role_id).execute(&mut *tx).await?;
    let n = sqlx::query("INSERT INTO role_permissions (role_id, permission_code) SELECT $1, code FROM permissions WHERE code = ANY($2)")
        .bind(role_id)
        .bind(&req.permissions)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if n as usize != req.permissions.len() {
        return Err(validation("Có quyền không hợp lệ"));
    }
    audit::log(&mut tx, Some(user.id), "PERMISSIONS", "role", Some(req.role.clone()), json!({"permissions": req.permissions})).await?;
    tx.commit().await?;
    role_permissions(pool).await
}
