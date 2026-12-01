use std::collections::BTreeSet;

use argon2::password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::audit;
use crate::error::{validation, AppError, AppResult};
use crate::settings;

#[derive(Clone, Debug, Serialize)]
pub struct CurrentUser {
    pub id: Uuid,
    pub username: String,
    pub full_name: String,
    pub must_change_password: bool,
    pub employee_id: Option<i64>,
    /// Main role code (ADMIN, THU_KHO, QUAN_LY, NHAN_VIEN); the UI picks its start page from it.
    pub role: Option<String>,
    pub roles: Vec<String>,
    pub permissions: BTreeSet<String>,
}

impl CurrentUser {
    pub fn has(&self, perm: &str) -> bool {
        self.permissions.contains(perm)
    }
    pub fn require(&self, perm: &str) -> AppResult<()> {
        if self.has(perm) {
            Ok(())
        } else {
            Err(AppError::Forbidden(perm.to_string()))
        }
    }
}

pub fn hash_password(password: &str) -> AppResult<String> {
    validate_password_strength(password)?;
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AppError::Internal(format!("hash error: {e}")))
}

fn dummy_hash() -> &'static str {
    static H: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    H.get_or_init(|| hash_password("dummy-password-1").unwrap_or_default())
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .map(|parsed| Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok())
        .unwrap_or(false)
}

pub fn validate_password_strength(password: &str) -> AppResult<()> {
    if password.chars().count() < 8 {
        return Err(validation("Password must be at least 8 characters"));
    }
    if !password.chars().any(|c| c.is_ascii_digit()) || !password.chars().any(|c| c.is_alphabetic()) {
        return Err(validation("Password must contain letters and digits"));
    }
    Ok(())
}

/// Loads a user with roles and effective permissions. Returns None for inactive or missing users.
pub async fn load_user(pool: &PgPool, user_id: Uuid) -> AppResult<Option<CurrentUser>> {
    let row: Option<(Uuid, String, String, bool, bool, Option<i64>)> = sqlx::query_as(
        "SELECT u.id, u.username, COALESCE(e.ten, u.full_name), u.must_change_password, u.is_active AND COALESCE(e.dang_hoat_dong, true), u.employee_id
         FROM users u LEFT JOIN employees e ON e.id = u.employee_id WHERE u.id = $1",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    let Some((id, username, full_name, must_change_password, is_active, employee_id)) = row else { return Ok(None) };
    if !is_active {
        return Ok(None);
    }
    let roles: Vec<String> = sqlx::query_scalar(
        "SELECT r.code FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = $1 ORDER BY r.code",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;
    let permissions: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT rp.permission_code FROM user_roles ur
         JOIN role_permissions rp ON rp.role_id = ur.role_id WHERE ur.user_id = $1",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;
    Ok(Some(CurrentUser {
        id,
        username,
        full_name,
        must_change_password,
        employee_id,
        role: ["ADMIN", "QUAN_LY", "THU_KHO", "NHAN_VIEN"].iter().find(|r| roles.iter().any(|x| x == *r)).map(|r| r.to_string()),
        roles,
        permissions: permissions.into_iter().collect(),
    }))
}

#[derive(Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

pub async fn login(pool: &PgPool, req: &LoginRequest) -> AppResult<CurrentUser> {
    let username = req.username.trim();
    let row: Option<(Uuid, String, bool, i32, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT u.id, u.password_hash, u.is_active AND COALESCE(e.dang_hoat_dong, true), u.failed_login_count, u.locked_until
         FROM users u LEFT JOIN employees e ON e.id = u.employee_id WHERE lower(u.username) = lower($1)",
    )
    .bind(username)
    .fetch_optional(pool)
    .await?;

    let fail = |user_id: Option<Uuid>, reason: &'static str| async move {
        sqlx::query("INSERT INTO login_history (user_id, username, success, reason) VALUES ($1,$2,false,$3)")
            .bind(user_id)
            .bind(username)
            .bind(reason)
            .execute(pool)
            .await?;
        Ok::<_, AppError>(())
    };

    let Some((id, hash, is_active, failed, locked_until)) = row else {
        // spend comparable time to avoid user enumeration by timing
        let _ = verify_password(&req.password, dummy_hash());
        fail(None, "unknown user").await?;
        return Err(AppError::Validation("Invalid username or password".into()));
    };
    if !is_active {
        fail(Some(id), "inactive").await?;
        return Err(AppError::Validation("This account is deactivated".into()));
    }
    if let Some(until) = locked_until {
        if until > Utc::now() {
            fail(Some(id), "locked").await?;
            return Err(AppError::Validation(format!(
                "Account locked after too many failed attempts. Try again after {}",
                until.format("%H:%M UTC")
            )));
        }
    }
    if !verify_password(&req.password, &hash) {
        let sec = settings::security(pool).await?;
        let failed = failed + 1;
        let lock = (failed >= sec.max_failed_logins).then(|| Utc::now() + Duration::minutes(sec.lockout_minutes));
        sqlx::query("UPDATE users SET failed_login_count = $2, locked_until = $3 WHERE id = $1")
            .bind(id)
            .bind(if lock.is_some() { 0 } else { failed })
            .bind(lock)
            .execute(pool)
            .await?;
        fail(Some(id), "bad password").await?;
        return Err(AppError::Validation("Invalid username or password".into()));
    }
    sqlx::query("UPDATE users SET failed_login_count = 0, locked_until = NULL, last_login_at = now() WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    sqlx::query("INSERT INTO login_history (user_id, username, success) VALUES ($1,$2,true)")
        .bind(id)
        .bind(username)
        .execute(pool)
        .await?;
    load_user(pool, id).await?.ok_or(AppError::Unauthorized)
}

#[derive(Deserialize)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

pub async fn change_password(pool: &PgPool, user: &CurrentUser, req: &ChangePasswordRequest) -> AppResult<()> {
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(user.id)
        .fetch_one(pool)
        .await?;
    if !verify_password(&req.current_password, &hash) {
        return Err(validation("Current password is incorrect"));
    }
    if req.current_password == req.new_password {
        return Err(validation("New password must differ from the current one"));
    }
    let new_hash = hash_password(&req.new_password)?;
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE users SET password_hash = $2, must_change_password = false, updated_at = now() WHERE id = $1")
        .bind(user.id)
        .bind(new_hash)
        .execute(&mut *tx)
        .await?;
    audit::log(&mut tx, Some(user.id), "PASSWORD_CHANGE", "user", Some(user.id.to_string()), serde_json::json!({})).await?;
    tx.commit().await?;
    Ok(())
}

/// True when no user exists yet (first launch): the UI then shows the "create administrator" screen.
pub async fn needs_setup(pool: &PgPool) -> AppResult<bool> {
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM users").fetch_one(pool).await?;
    Ok(n == 0)
}

#[derive(Deserialize)]
pub struct SetupRequest {
    pub username: String,
    pub full_name: String,
    pub password: String,
    #[serde(default)]
    pub company_name: Option<String>,
}

/// Creates the first administrator. Only allowed while the users table is empty (checked under a table lock).
pub async fn initial_setup(pool: &PgPool, req: &SetupRequest) -> AppResult<CurrentUser> {
    let username = req.username.trim();
    if username.len() < 3 {
        return Err(validation("Username must be at least 3 characters"));
    }
    let hash = hash_password(&req.password)?;
    let mut tx = pool.begin().await?;
    sqlx::query("LOCK TABLE users IN EXCLUSIVE MODE").execute(&mut *tx).await?;
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM users").fetch_one(&mut *tx).await?;
    if n > 0 {
        return Err(AppError::Conflict("The application is already set up".into()));
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (username, full_name, password_hash) VALUES ($1,$2,$3) RETURNING id",
    )
    .bind(username)
    .bind(req.full_name.trim())
    .bind(hash)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO user_roles (user_id, role_id) SELECT $1, id FROM roles WHERE code = 'ADMIN'")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if let Some(name) = req.company_name.as_deref().filter(|s| !s.trim().is_empty()) {
        sqlx::query("UPDATE application_settings SET value = jsonb_set(value, '{name}', to_jsonb($1::text)), updated_at = now() WHERE key = 'company'")
            .bind(name.trim())
            .execute(&mut *tx)
            .await?;
    }
    audit::log(&mut tx, Some(id), "SETUP", "user", Some(id.to_string()), serde_json::json!({"username": username})).await?;
    tx.commit().await?;
    load_user(pool, id).await?.ok_or(AppError::Unauthorized)
}
