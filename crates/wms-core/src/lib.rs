#![allow(clippy::type_complexity)]
//! Branch warehouse core (kho tổng + khu/lầu): PostgreSQL schema, business rules and the RPC surface
//! used by the Tauri desktop shell.

pub mod api;
pub mod audit;
pub mod auth;
pub mod backup;
pub mod catalog;
pub mod common;
pub mod db;
pub mod error;
pub mod kho;
pub mod sample;
pub mod settings;

pub use api::{dispatch, Ctx};
pub use error::{AppError, AppResult};
