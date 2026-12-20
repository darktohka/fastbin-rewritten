//! Configuration, health and about endpoints plus the JSON API 404.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;

use super::json_response;
use crate::config::EXPIRY_OPTIONS;
use crate::state::AppState;

#[derive(Serialize)]
struct HealthResponse {
    ok: bool,
}

pub async fn health() -> Response {
    json_response(StatusCode::OK, &HealthResponse { ok: true }, "no-cache")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConfigResponse {
    ok: bool,
    version: &'static str,
    captcha: CaptchaInfo,
    limits: LimitsInfo,
    expiry_options: Vec<ExpiryOption>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CaptchaInfo {
    enabled: bool,
    endpoint: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LimitsInfo {
    max_body_length: usize,
}

#[derive(Serialize)]
struct ExpiryOption {
    label: &'static str,
    seconds: Option<i64>,
}

pub async fn config(State(state): State<AppState>) -> Response {
    let response = ConfigResponse {
        ok: true,
        version: crate::VERSION,
        captcha: CaptchaInfo {
            enabled: state.config.captcha_enabled,
            endpoint: "/captcha/",
        },
        limits: LimitsInfo {
            max_body_length: state.config.limits_max_body_length,
        },
        expiry_options: EXPIRY_OPTIONS
            .iter()
            .map(|(label, seconds)| ExpiryOption {
                label,
                seconds: *seconds,
            })
            .collect(),
    };

    json_response(StatusCode::OK, &response, "no-cache")
}

#[derive(Serialize)]
struct AboutResponse<'a> {
    ok: bool,
    readme: &'a str,
}

pub async fn about(State(state): State<AppState>) -> Response {
    let response = AboutResponse {
        ok: true,
        readme: &state.about,
    };

    json_response(StatusCode::OK, &response, "public, max-age=300")
}

#[derive(Serialize)]
struct NotFoundResponse {
    ok: bool,
    error: &'static str,
}

/// Unknown `/api/*` paths must not fall through to the SPA.
pub async fn not_found() -> Response {
    json_response(
        StatusCode::NOT_FOUND,
        &NotFoundResponse {
            ok: false,
            error: "Not found.",
        },
        "no-store",
    )
}
