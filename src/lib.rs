//! fastbin backend library.
//!
//! The binary in `src/main.rs` is a thin wrapper around [`build_app`]; the
//! library target exists so integration tests can build a [`Config`] and an
//! [`AppState`] without touching the process environment.

pub mod config;
pub mod envelope;
pub mod error;
pub mod http;
pub mod keys;
pub mod secret;
pub mod state;
pub mod storage;

pub use config::Config;
pub use error::{ApiError, StorageError};
pub use http::build_app;
pub use state::AppState;

/// Crate version, also reported by `/api/config`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
