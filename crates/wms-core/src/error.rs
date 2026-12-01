use serde::Serialize;

/// Error returned to the UI. `code` is stable and machine-readable, `message` is for humans.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Validation(String),
    #[error("{0} not found")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("Not signed in")]
    Unauthorized,
    #[error("You do not have permission: {0}")]
    Forbidden(String),
    #[error("{0}")]
    InsufficientStock(String),
    #[error("Database error: {0}")]
    Database(String),
    #[error("{0}")]
    Internal(String),
}

pub type AppResult<T> = Result<T, AppError>;

#[derive(Serialize)]
pub struct ErrorBody {
    pub code: &'static str,
    pub message: String,
}

impl AppError {
    pub fn code(&self) -> &'static str {
        match self {
            AppError::Validation(_) => "VALIDATION",
            AppError::NotFound(_) => "NOT_FOUND",
            AppError::Conflict(_) => "CONFLICT",
            AppError::Unauthorized => "UNAUTHORIZED",
            AppError::Forbidden(_) => "FORBIDDEN",
            AppError::InsufficientStock(_) => "INSUFFICIENT_STOCK",
            AppError::Database(_) => "DATABASE",
            AppError::Internal(_) => "INTERNAL",
        }
    }
    pub fn body(&self) -> ErrorBody {
        ErrorBody { code: self.code(), message: self.to_string() }
    }
}

pub fn validation(msg: impl Into<String>) -> AppError {
    AppError::Validation(msg.into())
}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        match &e {
            sqlx::Error::RowNotFound => AppError::NotFound("Record".into()),
            sqlx::Error::Database(db) => match db.code().as_deref() {
                Some("23505") => AppError::Conflict(format!(
                    "Duplicate value ({})",
                    db.constraint().unwrap_or("unique constraint")
                )),
                Some("23503") => AppError::Conflict(
                    "The record is referenced by other data and cannot be changed or deleted".into(),
                ),
                Some("23514") => AppError::Validation(format!(
                    "Invalid value ({})",
                    db.constraint().unwrap_or("check constraint")
                )),
                Some("40P01") | Some("40001") => {
                    AppError::Conflict("Concurrent update detected, please retry".into())
                }
                _ => AppError::Database(db.message().to_string()),
            },
            sqlx::Error::PoolTimedOut | sqlx::Error::Io(_) | sqlx::Error::PoolClosed => AppError::Database(
                "Cannot reach the PostgreSQL service. Check that the 'WMS-PostgreSQL' Windows service is running.".into(),
            ),
            _ => AppError::Database(e.to_string()),
        }
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        AppError::Validation(format!("Invalid request: {e}"))
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        AppError::Internal(e.to_string())
    }
}
