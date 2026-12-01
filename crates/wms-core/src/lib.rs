#![allow(clippy::type_complexity)]
//! Warehouse management core: PostgreSQL schema, business rules and the RPC surface
//! used by the Tauri desktop shell.

pub mod adjustments;
pub mod api;
pub mod audit;
pub mod auth;
pub mod backup;
pub mod common;
pub mod db;
pub mod docs;
pub mod error;
pub mod import_export;
pub mod inventory;
pub mod issues;
pub mod master;
pub mod purchasing;
pub mod receipts;
pub mod reports;
pub mod sample;
pub mod seq;
pub mod settings;
pub mod transfers;
pub mod users;

pub use api::{dispatch, Ctx};
pub use error::{AppError, AppResult};
