//! Document creation and retrieval.

use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use base64::prelude::{BASE64_STANDARD, Engine as _};
use bytes::Bytes;
use serde::{Deserialize, Serialize};

use super::{RawBody, json_response, text_response};
use crate::config::is_allowed_expiry;
use crate::envelope::{CryptoParams, Envelope, StoredSnippet};
use crate::error::ApiError;
use crate::keys;
use crate::state::AppState;

const MAX_AUTHOR_LENGTH: usize = 64;
const CAPTCHA_FAILED: &str = "Captcha verification failed. Please try again.";
const MISSING_DOCUMENT: &str = "File does not exist.";

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateBody {
    #[serde(default)]
    contents: Option<String>,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    expires_in: Option<serde_json::Value>,
    #[serde(default)]
    encrypted: Option<bool>,
    #[serde(default)]
    crypto: Option<CryptoParams>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CreateResponse<'a> {
    ok: bool,
    key: &'a str,
    secret: &'a str,
    expires_at: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DocumentResponse<'a> {
    ok: bool,
    contents: &'a str,
    encrypted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    crypto: Option<&'a CryptoParams>,
    author: Option<&'a str>,
    created_at: i64,
    expires_at: Option<i64>,
}

/// `POST /api/documents` and `POST /documents`.
pub async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: RawBody,
) -> Result<Response, ApiError> {
    // Captcha is checked before anything else, including body parsing.
    if let Some(captcha) = &state.captcha {
        let token = headers
            .get("x-captcha-token")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        let valid = captcha
            .consume_token(token, &headers)
            .await
            .unwrap_or(false);
        if !valid {
            return Err(ApiError::forbidden(CAPTCHA_FAILED));
        }
    }

    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let is_json = mime == "application/json" || mime.ends_with("+json");

    let (contents, author, expires_in, encrypted, crypto) = if is_json {
        let parsed: CreateBody = serde_json::from_slice(&body.0)
            .map_err(|_| ApiError::bad_request("Invalid JSON body."))?;
        (
            parsed.contents.unwrap_or_default(),
            parsed.author,
            parse_expiry(parsed.expires_in)?,
            parsed.encrypted.unwrap_or(false),
            parsed.crypto,
        )
    } else {
        let contents = String::from_utf8(body.0.to_vec())
            .map_err(|_| ApiError::bad_request("Request body is not valid UTF-8."))?;
        (contents, None, None, false, None)
    };

    if contents.is_empty() {
        return Err(ApiError::json(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Contents is too short",
        ));
    }

    let max_length = state.config.limits_max_body_length;
    if contents.chars().count() > max_length {
        return Err(ApiError::json(
            StatusCode::UNPROCESSABLE_ENTITY,
            format!("Your snippet needs to be less than {max_length} characters long."),
        ));
    }

    let author = sanitize_author(author)?;

    let crypto = if encrypted {
        let crypto = crypto.ok_or_else(invalid_crypto)?;
        validate_crypto(&crypto, &contents)?;
        Some(crypto)
    } else {
        None
    };

    let now = now_ms();
    let expires_at = expires_in.map(|seconds| now.saturating_add(seconds.saturating_mul(1000)));
    let envelope = if encrypted {
        Envelope::encrypted(
            contents,
            crypto.expect("validated above"),
            author,
            now,
            expires_at,
        )
    } else {
        Envelope::plaintext(contents, author, now, expires_at)
    };

    let data = envelope
        .to_bytes()
        .map_err(|error| storage_failure("encode envelope", error))?;

    let key = allocate_key(&state).await?;
    state
        .storage
        .create(&key, Bytes::from(data))
        .await
        .map_err(|error| storage_failure("create snippet", error))?;

    let secret = crate::secret::sign(&state.config.server_secret, &key);
    let response = CreateResponse {
        ok: true,
        key: &key,
        secret: &secret,
        expires_at,
    };

    Ok(json_response(StatusCode::OK, &response, "no-store"))
}

/// `GET /api/documents/{key}` and `GET /documents/{key}`.
pub async fn get(
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> Result<Response, ApiError> {
    let Some(snippet) = load_snippet(&state, &key).await? else {
        return Err(ApiError::missing_document());
    };

    let response = DocumentResponse {
        ok: true,
        contents: &snippet.contents,
        encrypted: snippet.encrypted,
        crypto: snippet.crypto.as_ref(),
        author: snippet.author.as_deref(),
        created_at: snippet.created_at,
        expires_at: snippet.expires_at,
    };

    Ok(json_response(StatusCode::OK, &response, "no-store"))
}

/// `GET /api/documents/{key}/raw` and `GET /raw/{key}`.
pub async fn raw(
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> Result<Response, ApiError> {
    let Some(snippet) = load_snippet(&state, &key).await? else {
        return Err(ApiError::text(StatusCode::NOT_FOUND, MISSING_DOCUMENT));
    };

    if snippet.encrypted {
        return Err(ApiError::text(
            StatusCode::FORBIDDEN,
            "This snippet is password protected.",
        ));
    }

    Ok(text_response(
        StatusCode::OK,
        snippet.contents,
        "text/plain; charset=utf-8",
        "no-store",
    ))
}

async fn load_snippet(state: &AppState, key: &str) -> Result<Option<StoredSnippet>, ApiError> {
    if !keys::is_valid_key(key) {
        return Ok(None);
    }

    let data = match state.storage.get(key).await {
        Ok(Some(data)) => data,
        Ok(None) => return Ok(None),
        Err(error) => return Err(storage_failure("read snippet", error)),
    };

    let snippet = StoredSnippet::from_storage_bytes(&data);
    if snippet.is_expired(now_ms()) {
        // Best-effort cleanup; the client still sees a 404 either way.
        if let Err(error) = state.storage.delete(key).await {
            tracing::warn!(key, error = %error, "failed to delete expired snippet");
        }
        return Ok(None);
    }

    Ok(Some(snippet))
}

async fn allocate_key(state: &AppState) -> Result<String, ApiError> {
    let mut key =
        keys::generate_key().map_err(|error| storage_failure("generate snippet key", error))?;
    let mut retries = 0;

    loop {
        let exists = state
            .storage
            .exists(&key)
            .await
            .map_err(|error| storage_failure("check snippet key", error))?;
        if !exists {
            return Ok(key);
        }

        if retries >= 24 {
            return Err(ApiError::internal(
                "Failed to allocate a unique snippet id.",
            ));
        }
        retries += 1;
        key =
            keys::generate_key().map_err(|error| storage_failure("generate snippet key", error))?;
    }
}

fn sanitize_author(author: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(author) = author else {
        return Ok(None);
    };

    let author = author
        .trim()
        .chars()
        .filter(|character| !character.is_control())
        .collect::<String>();

    if author.chars().count() > MAX_AUTHOR_LENGTH {
        return Err(ApiError::json(
            StatusCode::UNPROCESSABLE_ENTITY,
            format!("Author can be at most {MAX_AUTHOR_LENGTH} characters long."),
        ));
    }

    Ok((!author.is_empty()).then_some(author))
}

fn parse_expiry(value: Option<serde_json::Value>) -> Result<Option<i64>, ApiError> {
    let invalid = || ApiError::json(StatusCode::UNPROCESSABLE_ENTITY, "Invalid expiry duration.");

    match value {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Number(number)) => {
            let seconds = number.as_i64().ok_or_else(invalid)?;
            if is_allowed_expiry(Some(seconds)) {
                Ok(Some(seconds))
            } else {
                Err(invalid())
            }
        }
        Some(_) => Err(invalid()),
    }
}

fn invalid_crypto() -> ApiError {
    ApiError::bad_request("Invalid encryption parameters.")
}

fn validate_crypto(crypto: &CryptoParams, contents: &str) -> Result<(), ApiError> {
    if crypto.alg != "AES-256-GCM" || crypto.kdf != "PBKDF2-SHA256" {
        return Err(invalid_crypto());
    }

    let salt = BASE64_STANDARD
        .decode(&crypto.salt)
        .map_err(|_| invalid_crypto())?;
    if salt.len() != 16 {
        return Err(invalid_crypto());
    }

    let iv = BASE64_STANDARD
        .decode(&crypto.iv)
        .map_err(|_| invalid_crypto())?;
    if iv.len() != 12 {
        return Err(invalid_crypto());
    }

    if !(10_000..=1_000_000).contains(&crypto.iterations) {
        return Err(invalid_crypto());
    }

    let ciphertext = BASE64_STANDARD
        .decode(contents)
        .map_err(|_| invalid_crypto())?;
    if ciphertext.is_empty() {
        return Err(invalid_crypto());
    }

    Ok(())
}

fn storage_failure(operation: &str, error: impl std::fmt::Display) -> ApiError {
    tracing::error!(operation, error = %error, "storage operation failed");
    ApiError::internal("Storage operation failed.")
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}
