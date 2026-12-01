use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::audit;
use crate::auth::{self, CurrentUser};
use crate::common::{code, opt, paged, required, ListParams, Page};
use crate::error::{validation, AppError, AppResult};

pub async fn list(pool: &PgPool, p: &ListParams) -> AppResult<Page> {
    let pattern = p.search_pattern();
    paged(pool,
        "u.id, u.username, u.full_name, u.email, u.is_active, u.must_change_password, u.last_login_at, u.locked_until, u.created_at,
         COALESCE((SELECT json_agg(r.code ORDER BY r.code) FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = u.id), '[]'::json) AS roles",
        |q| {
            q.push("FROM users u WHERE true");
            if let Some(pat) = &pattern {
                q.push(" AND (u.username ILIKE ").push_bind(pat.clone()).push(" OR u.full_name ILIKE ").push_bind(pat.clone()).push(")");
            }
        },
        &p.order_by(&[("username", "u.username"), ("full_name", "u.full_name"), ("last_login_at", "u.last_login_at")], "u.username"),
        p).await
}

#[derive(Deserialize)]
pub struct UserInput {
    pub id: Option<Uuid>,
    pub username: String,
    pub full_name: String,
    pub email: Option<String>,
    /// required for new users; ignored for updates (use reset_password)
    pub password: Option<String>,
    pub roles: Vec<String>,
    pub is_active: Option<bool>,
}

async fn admin_count_excluding(tx: &mut sqlx::PgConnection, user_id: Uuid) -> AppResult<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(DISTINCT u.id) FROM users u JOIN user_roles ur ON ur.user_id = u.id JOIN roles r ON r.id = ur.role_id
         WHERE r.code = 'ADMIN' AND u.is_active AND u.id <> $1")
        .bind(user_id).fetch_one(tx).await?)
}

pub async fn save(pool: &PgPool, actor: &CurrentUser, input: UserInput) -> AppResult<Uuid> {
    let username = required("Username", &input.username)?;
    if username.len() < 3 || !username.chars().all(|c| c.is_alphanumeric() || "._-".contains(c)) {
        return Err(validation("Username must be at least 3 characters: letters, digits, . _ -"));
    }
    let full_name = required("Full name", &input.full_name)?;
    if input.roles.is_empty() {
        return Err(validation("Assign at least one role"));
    }
    let mut tx = pool.begin().await?;
    let role_ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM roles WHERE code = ANY($1)")
        .bind(&input.roles).fetch_all(&mut *tx).await?;
    if role_ids.len() != input.roles.len() {
        return Err(validation("Unknown role"));
    }
    let active = input.is_active.unwrap_or(true);
    let id: Uuid = match input.id {
        Some(id) => {
            if (!active || !input.roles.iter().any(|r| r == "ADMIN")) && admin_count_excluding(&mut tx, id).await? == 0 {
                let is_admin: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = $1 AND r.code = 'ADMIN')")
                    .bind(id).fetch_one(&mut *tx).await?;
                if is_admin {
                    return Err(validation("At least one active administrator must remain"));
                }
            }
            sqlx::query_scalar("UPDATE users SET username=$2, full_name=$3, email=$4, is_active=$5, updated_at=now() WHERE id=$1 RETURNING id")
                .bind(id).bind(&username).bind(&full_name).bind(opt(&input.email)).bind(active)
                .fetch_optional(&mut *tx).await?.ok_or_else(|| AppError::NotFound("User".into()))?
        }
        None => {
            let pw = input.password.as_deref().ok_or_else(|| validation("Password is required"))?;
            let hash = auth::hash_password(pw)?;
            sqlx::query_scalar("INSERT INTO users (username, full_name, email, password_hash, is_active, must_change_password) VALUES ($1,$2,$3,$4,$5,true) RETURNING id")
                .bind(&username).bind(&full_name).bind(opt(&input.email)).bind(hash).bind(active).fetch_one(&mut *tx).await?
        }
    };
    sqlx::query("DELETE FROM user_roles WHERE user_id = $1").bind(id).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO user_roles (user_id, role_id) SELECT $1, unnest($2::uuid[])").bind(id).bind(&role_ids).execute(&mut *tx).await?;
    audit::log(&mut tx, Some(actor.id), if input.id.is_some() { "UPDATE" } else { "CREATE" }, "user", Some(id.to_string()),
        json!({"username": username, "roles": input.roles, "active": active})).await?;
    tx.commit().await?;
    Ok(id)
}

pub async fn reset_password(pool: &PgPool, actor: &CurrentUser, id: Uuid, new_password: &str) -> AppResult<()> {
    let hash = auth::hash_password(new_password)?;
    let mut tx = pool.begin().await?;
    let n = sqlx::query("UPDATE users SET password_hash=$2, must_change_password=true, failed_login_count=0, locked_until=NULL, updated_at=now() WHERE id=$1")
        .bind(id).bind(hash).execute(&mut *tx).await?.rows_affected();
    if n == 0 {
        return Err(AppError::NotFound("User".into()));
    }
    audit::log(&mut tx, Some(actor.id), "RESET_PASSWORD", "user", Some(id.to_string()), json!({})).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn roles(pool: &PgPool) -> AppResult<Value> {
    let roles: Value = sqlx::query_scalar(
        "SELECT COALESCE(json_agg(t ORDER BY t.is_system DESC, t.code), '[]'::json) FROM (
           SELECT r.id, r.code, r.name, r.description, r.is_system,
             COALESCE((SELECT json_agg(rp.permission_code ORDER BY rp.permission_code) FROM role_permissions rp WHERE rp.role_id = r.id), '[]'::json) AS permissions,
             (SELECT count(*) FROM user_roles ur WHERE ur.role_id = r.id) AS user_count
           FROM roles r) t")
        .fetch_one(pool).await?;
    let permissions: Value = sqlx::query_scalar("SELECT COALESCE(json_agg(p ORDER BY p.module, p.code), '[]'::json) FROM permissions p")
        .fetch_one(pool).await?;
    Ok(json!({"roles": roles, "permissions": permissions}))
}

#[derive(Deserialize)]
pub struct RoleInput {
    pub id: Option<Uuid>,
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub permissions: Vec<String>,
}

/// Edits role permissions (the Administrator role always keeps every permission).
pub async fn save_role(pool: &PgPool, actor: &CurrentUser, input: RoleInput) -> AppResult<Uuid> {
    let c = code("Role code", &input.code)?;
    let name = required("Role name", &input.name)?;
    let mut tx = pool.begin().await?;
    let id: Uuid = match input.id {
        Some(id) => {
            let existing: String = sqlx::query_scalar("SELECT code FROM roles WHERE id = $1").bind(id)
                .fetch_optional(&mut *tx).await?.ok_or_else(|| AppError::NotFound("Role".into()))?;
            if existing == "ADMIN" {
                return Err(validation("The Administrator role cannot be changed"));
            }
            sqlx::query("UPDATE roles SET name=$2, description=$3, code = CASE WHEN is_system THEN code ELSE $4 END WHERE id=$1")
                .bind(id).bind(&name).bind(opt(&input.description)).bind(&c).execute(&mut *tx).await?;
            id
        }
        None => sqlx::query_scalar("INSERT INTO roles (code, name, description) VALUES ($1,$2,$3) RETURNING id")
            .bind(&c).bind(&name).bind(opt(&input.description)).fetch_one(&mut *tx).await?,
    };
    sqlx::query("DELETE FROM role_permissions WHERE role_id = $1").bind(id).execute(&mut *tx).await?;
    let n = sqlx::query("INSERT INTO role_permissions (role_id, permission_code) SELECT $1, code FROM permissions WHERE code = ANY($2)")
        .bind(id).bind(&input.permissions).execute(&mut *tx).await?.rows_affected();
    if n as usize != input.permissions.len() {
        return Err(validation("Unknown permission in list"));
    }
    audit::log(&mut tx, Some(actor.id), "UPDATE", "role", Some(id.to_string()), json!({"code": c, "permissions": input.permissions})).await?;
    tx.commit().await?;
    Ok(id)
}
