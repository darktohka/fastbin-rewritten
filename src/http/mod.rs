//! HTTP router wiring, static file serving and response helpers.

pub mod api;
pub mod delete;
pub mod documents;

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, FromRequest, Request};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use bytes::Bytes;
use serde::Serialize;
use tower::ServiceExt as _;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;

use crate::error::ApiError;
use crate::state::AppState;

/// Build the full application router.
///
/// API routes are registered before the static-file fallback so unknown
/// `/api/*` paths return JSON instead of the SPA index. Static assets are
/// mounted separately from the SPA fallback, so a missing `/assets/*` file is a
/// real 404.
pub fn build_app(state: AppState) -> Router {
    let max_payload = state.config.limits_max_payload_size;

    let api_router = Router::new()
        .route("/config", get(api::config))
        .route("/about", get(api::about))
        .route("/documents", post(documents::create))
        .route("/documents/{key}", get(documents::get))
        .route("/documents/{key}/raw", get(documents::raw))
        .route(
            "/delete/{secret}",
            get(delete::check).delete(delete::delete),
        )
        .fallback(api::not_found)
        .layer(DefaultBodyLimit::max(max_payload));

    // Haste-compatible aliases used by the CLI and third-party clients.
    let legacy_router = Router::new()
        .route("/documents", post(documents::create))
        .route("/documents/{key}", get(documents::get))
        .route("/raw/{key}", get(documents::raw))
        .layer(DefaultBodyLimit::max(max_payload));

    let mut app = Router::new()
        .route("/healthz", get(api::health))
        .nest("/api", api_router)
        .merge(legacy_router)
        .with_state(state.clone());

    if let Some(captcha) = state.captcha.clone() {
        app = app.nest("/captcha", pow_captcha_axum::captcha_router(captcha));
    }

    let static_router = static_router(&state.config.dist_dir);
    app = app.fallback_service(static_router);

    app.layer(SetResponseHeaderLayer::overriding(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    ))
    .layer(SetResponseHeaderLayer::overriding(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    ))
}

fn static_router(dist_dir: &std::path::Path) -> Router {
    let assets = ServeDir::new(dist_dir.join("assets"));
    let assets_router =
        Router::new()
            .nest_service("/assets", assets)
            .layer(SetResponseHeaderLayer::overriding(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=31536000, immutable"),
            ));

    let index = ServeFile::new(dist_dir.join("index.html"));
    let serve_root = ServeDir::new(dist_dir)
        // `fallback` keeps the file's 200 status; `not_found_service` would
        // force a 404. SPA routes must return index.html with 200.
        .fallback(index);

    // Only GET/HEAD reach the static service. Other methods (for example a
    // POST to an unmounted `/captcha/*` route) get a plain 404 instead of
    // ServeDir's 405.
    let root_service = tower::service_fn(move |request: Request| {
        let service = serve_root.clone();
        async move {
            if request.method() == axum::http::Method::GET
                || request.method() == axum::http::Method::HEAD
            {
                match service.oneshot(request).await {
                    Ok(response) => Ok::<_, std::convert::Infallible>(response.map(Body::new)),
                    Err(never) => match never {},
                }
            } else {
                Ok(StatusCode::NOT_FOUND.into_response())
            }
        }
    });

    let root_router =
        Router::new()
            .fallback_service(root_service)
            .layer(SetResponseHeaderLayer::overriding(
                header::CACHE_CONTROL,
                HeaderValue::from_static("no-cache"),
            ));

    Router::new().merge(assets_router).merge(root_router)
}

/// JSON response with an explicit cache policy.
pub(crate) fn json_response<T: Serialize>(
    status: StatusCode,
    value: &T,
    cache_control: &'static str,
) -> Response {
    let body = serde_json::to_vec(value)
        .unwrap_or_else(|_| br#"{"ok":false,"error":"Serialization failed."}"#.to_vec());

    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, cache_control)
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// Plain-text response with an explicit cache policy.
pub(crate) fn text_response(
    status: StatusCode,
    body: impl Into<String>,
    content_type: &'static str,
    cache_control: &'static str,
) -> Response {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, cache_control)
        .body(Body::from(body.into()))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// Request body buffered by axum, with JSON error responses for rejections.
///
/// `DefaultBodyLimit` on the API routers still enforces the payload cap; this
/// extractor exists so an oversized body produces a clean JSON 413 instead of
/// axum's default plain-text rejection.
pub struct RawBody(pub Bytes);

impl<S> FromRequest<S> for RawBody
where
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        match <Bytes as FromRequest<S>>::from_request(req, state).await {
            Ok(bytes) => Ok(Self(bytes)),
            Err(rejection) => {
                if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
                    Err(ApiError::json(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "Request body is too large.",
                    ))
                } else {
                    Err(ApiError::bad_request("Failed to read request body."))
                }
            }
        }
    }
}

/// Build the about-page markdown once at startup.
///
/// `[ABUSE_REPORT_EMAIL]` is substituted with the configured address, or with
/// `[EMAIL NOT PROVIDED]`. A missing file is logged and yields an empty
/// readme; the server still starts.
pub fn load_about(config: &crate::config::Config) -> Arc<str> {
    match std::fs::read_to_string(&config.about_file) {
        Ok(contents) => {
            let email = config
                .abuse_report_email
                .as_deref()
                .filter(|email| !email.trim().is_empty())
                .unwrap_or("[EMAIL NOT PROVIDED]");
            contents.replace("[ABUSE_REPORT_EMAIL]", email).into()
        }
        Err(error) => {
            tracing::warn!(
                path = %config.about_file.display(),
                error = %error,
                "could not read ABOUT_FILE; /api/about will return an empty readme"
            );
            Arc::from("")
        }
    }
}
