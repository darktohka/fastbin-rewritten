//! Delete-token validation and snippet deletion.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;

use super::json_response;
use crate::error::ApiError;
use crate::state::AppState;

const INVALID_SECRET: &str = "Failed to decrypt secret. Snippet not found.";
const MISSING_SNIPPET: &str = "Snippet not found!";

#[derive(Serialize)]
struct DeleteResponse<'a> {
    ok: bool,
    key: &'a str,
}

/// `GET /api/delete/{secret}` — validate the token and check the snippet.
pub async fn check(
    State(state): State<AppState>,
    Path(secret): Path<String>,
) -> Result<Response, ApiError> {
    let key = verify_or_error(&state, &secret)?;

    let exists = state
        .storage
        .exists(&key)
        .await
        .map_err(|error| storage_failure("check snippet", error))?;
    if !exists {
        return Err(ApiError::not_found(MISSING_SNIPPET));
    }

    Ok(json_response(
        StatusCode::OK,
        &DeleteResponse {
            ok: true,
            key: &key,
        },
        "no-store",
    ))
}

/// `DELETE /api/delete/{secret}` — validate the token and delete the snippet.
pub async fn delete(
    State(state): State<AppState>,
    Path(secret): Path<String>,
) -> Result<Response, ApiError> {
    let key = verify_or_error(&state, &secret)?;

    let exists = state
        .storage
        .exists(&key)
        .await
        .map_err(|error| storage_failure("check snippet", error))?;
    if !exists {
        return Err(ApiError::not_found(MISSING_SNIPPET));
    }

    state
        .storage
        .delete(&key)
        .await
        .map_err(|error| storage_failure("delete snippet", error))?;

    Ok(json_response(
        StatusCode::OK,
        &DeleteResponse {
            ok: true,
            key: &key,
        },
        "no-store",
    ))
}

fn verify_or_error(state: &AppState, secret: &str) -> Result<String, ApiError> {
    crate::secret::verify(&state.config.server_secret, secret)
        .ok_or_else(|| ApiError::bad_request(INVALID_SECRET))
}

fn storage_failure(operation: &str, error: impl std::fmt::Display) -> ApiError {
    tracing::error!(operation, error = %error, "storage operation failed");
    ApiError::internal("Storage operation failed.")
}
