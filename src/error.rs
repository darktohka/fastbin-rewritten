//! Error types shared by the HTTP layer and storage backends.

use axum::body::Body;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

/// How an [`ApiError`] should be rendered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorBody {
    /// `{"ok":false,"error":"..."}`
    Json,
    /// Plain text without a JSON wrapper (used by the `raw` endpoints).
    Text,
}

/// An error returned from an HTTP handler.
#[derive(Debug, thiserror::Error)]
#[error("{}: {}", .status.as_u16(), .message)]
pub struct ApiError {
    pub status: StatusCode,
    pub message: String,
    pub body: ErrorBody,
}

impl ApiError {
    pub fn json(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
            body: ErrorBody::Json,
        }
    }

    pub fn text(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
            body: ErrorBody::Text,
        }
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::json(StatusCode::BAD_REQUEST, message)
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::json(StatusCode::FORBIDDEN, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::json(StatusCode::NOT_FOUND, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::json(StatusCode::INTERNAL_SERVER_ERROR, message)
    }

    pub fn missing_document() -> Self {
        Self::not_found("File does not exist.")
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self.body {
            ErrorBody::Text => Response::builder()
                .status(self.status)
                .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
                .header(header::CACHE_CONTROL, "no-store")
                .body(Body::from(self.message))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
            ErrorBody::Json => {
                let body = serde_json::json!({
                    "ok": false,
                    "error": self.message,
                });
                let body = serde_json::to_vec(&body)
                    .unwrap_or_else(|_| br#"{"ok":false,"error":"Internal error."}"#.to_vec());

                Response::builder()
                    .status(self.status)
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::CACHE_CONTROL, "no-store")
                    .body(Body::from(body))
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
            }
        }
    }
}

impl From<StatusCode> for ApiError {
    fn from(status: StatusCode) -> Self {
        Self::json(
            status,
            status.canonical_reason().unwrap_or("Request failed."),
        )
    }
}

/// Convenience conversion when a handler expected no failure.
pub fn internal_error(message: impl Into<String>) -> ApiError {
    ApiError::internal(message)
}

/// Errors produced by storage backends.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("storage is misconfigured: {0}")]
    Config(String),
    #[error("storage I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("storage network error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("storage request failed with status {status}: {body}")]
    Status { status: u16, body: String },
    #[error("invalid storage response: {0}")]
    Invalid(String),
    #[error("{0}")]
    Other(String),
}

impl StorageError {
    /// A short, non-sensitive message safe to log and return to clients.
    pub fn public_message(&self) -> &'static str {
        "Storage operation failed."
    }
}
