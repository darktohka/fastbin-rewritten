//! End-to-end API tests driving the router with `tower::ServiceExt::oneshot`.
//!
//! Storage is a real file backend rooted in a temporary directory; no network
//! access is required.

use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use base64::prelude::{BASE64_STANDARD, Engine as _};
use fastbin::config::Config;
use fastbin::http::load_about;
use fastbin::state::AppState;
use fastbin::storage::StorageConfig;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

struct Harness {
    router: Router,
    config: Config,
    _storage_dir: TempDir,
    storage_path: PathBuf,
}

fn harness(mut config: Config) -> Harness {
    let storage_dir = tempfile::tempdir().unwrap();
    config.storage = StorageConfig::File {
        location: storage_dir.path().to_path_buf(),
    };
    let storage_path = storage_dir.path().to_path_buf();
    let storage = config.storage.build().unwrap();
    let captcha = AppState::captcha_from_config(&config);
    let about = load_about(&config);
    let config = Arc::new(config);
    let router = fastbin::build_app(AppState {
        config: Arc::clone(&config),
        storage,
        captcha,
        about,
    });

    Harness {
        router,
        config: (*config).clone(),
        _storage_dir: storage_dir,
        storage_path,
    }
}

/// Config with the captcha turned off for tests that only exercise storage,
/// validation and API shapes.
fn no_captcha_config() -> Config {
    Config {
        captcha_enabled: false,
        ..Config::default()
    }
}

fn json_request(method: Method, uri: &str, body: &Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(body).unwrap()))
        .unwrap()
}

fn text_request(method: Method, uri: &str, body: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Body::from(body.to_owned()))
        .unwrap()
}

fn get(uri: &str) -> Request<Body> {
    Request::builder()
        .method(Method::GET)
        .uri(uri)
        .body(Body::empty())
        .unwrap()
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, headers, body)
}

fn json_body(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap_or_else(|error| {
        panic!(
            "expected JSON, got {error}: {}",
            String::from_utf8_lossy(body)
        )
    })
}

async fn create_snippet(app: &Router, value: &Value) -> Value {
    let (status, _, body) = send(app, json_request(Method::POST, "/api/documents", value)).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    json_body(&body)
}

#[tokio::test]
async fn create_read_raw_delete_roundtrip() {
    let h = harness(no_captcha_config());
    let app = &h.router;

    let created = create_snippet(
        app,
        &json!({
            "contents": "hello world",
            "author": "  Alice  ",
            "expiresIn": 3600
        }),
    )
    .await;

    assert_eq!(created["ok"], true);
    let key = created["key"].as_str().unwrap();
    assert_eq!(key.len(), 8);
    assert!(
        key.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    );
    let secret = created["secret"].as_str().unwrap();
    assert!(secret.starts_with(&format!("{key}.")));
    let expires_at = created["expiresAt"].as_i64().unwrap();
    assert!(expires_at > 0);

    let (status, headers, body) = send(app, get(&format!("/api/documents/{key}"))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    let document = json_body(&body);
    assert_eq!(document["ok"], true);
    assert_eq!(document["contents"], "hello world");
    assert_eq!(document["encrypted"], false);
    assert_eq!(document["author"], "Alice");
    assert_eq!(document["expiresAt"], expires_at);
    assert!(document["createdAt"].as_i64().unwrap() > 0);
    assert!(document.get("crypto").is_none());

    let (status, headers, body) = send(app, get(&format!("/raw/{key}"))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "text/plain; charset=utf-8");
    assert_eq!(body, b"hello world");

    let (status, _, body) = send(app, get(&format!("/api/delete/{secret}"))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json_body(&body)["key"], key);

    let (status, _, body) = send(
        app,
        Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/delete/{secret}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json_body(&body)["key"], key);

    let (status, _, body) = send(app, get(&format!("/api/documents/{key}"))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(json_body(&body)["error"], "File does not exist.");
}

#[tokio::test]
async fn legacy_documents_and_raw_aliases() {
    let h = harness(no_captcha_config());
    let app = &h.router;

    let (status, _, body) = send(app, text_request(Method::POST, "/documents", "haste text")).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let created = json_body(&body);
    let key = created["key"].as_str().unwrap();

    let (status, _, body) = send(app, get(&format!("/documents/{key}"))).await;
    assert_eq!(status, StatusCode::OK);
    let document = json_body(&body);
    assert_eq!(document["contents"], "haste text");
    assert_eq!(document["author"], Value::Null);

    let (status, _, body) = send(app, get(&format!("/raw/{key}"))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"haste text");
}

#[tokio::test]
async fn validates_input() {
    let h = harness(no_captcha_config());
    let app = &h.router;

    let cases = [
        (json!({ "contents": "" }), StatusCode::UNPROCESSABLE_ENTITY),
        (
            json!({ "contents": "x", "expiresIn": 12345 }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({ "contents": "x", "expiresIn": -1 }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({ "contents": "x", "expiresIn": "1 hour" }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({ "contents": "x", "author": "a".repeat(65) }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({ "contents": "x", "encrypted": true }),
            StatusCode::BAD_REQUEST,
        ),
    ];

    for (value, expected) in cases {
        let (status, _, body) =
            send(app, json_request(Method::POST, "/api/documents", &value)).await;
        assert_eq!(
            status,
            expected,
            "payload {value}: {}",
            String::from_utf8_lossy(&body)
        );
        assert_eq!(json_body(&body)["ok"], false);
    }

    let empty = send(app, text_request(Method::POST, "/api/documents", "")).await;
    assert_eq!(empty.0, StatusCode::UNPROCESSABLE_ENTITY);

    // Author control characters are stripped, and whitespace-only authors
    // become null.
    let created = create_snippet(
        app,
        &json!({ "contents": "x", "author": " Ali\u{0007}ce\n " }),
    )
    .await;
    let key = created["key"].as_str().unwrap();
    let (_, _, body) = send(app, get(&format!("/api/documents/{key}"))).await;
    assert_eq!(json_body(&body)["author"], "Alice");
}

#[tokio::test]
async fn enforces_body_length_limit() {
    let config = Config {
        limits_max_body_length: 20,
        captcha_enabled: false,
        ..Default::default()
    };
    let h = harness(config);
    let app = &h.router;

    let (status, _, body) = send(
        app,
        json_request(
            Method::POST,
            "/api/documents",
            &json!({ "contents": "a".repeat(21) }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        json_body(&body)["error"]
            .as_str()
            .unwrap()
            .contains("less than 20 characters")
    );
}

#[tokio::test]
async fn enforces_payload_limit_with_json_413() {
    let config = Config {
        limits_max_payload_size: 64,
        captcha_enabled: false,
        ..Default::default()
    };
    let h = harness(config);
    let app = &h.router;

    let (status, headers, body) = send(
        app,
        json_request(
            Method::POST,
            "/api/documents",
            &json!({ "contents": "x".repeat(100) }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(headers[header::CONTENT_TYPE], "application/json");
    assert_eq!(json_body(&body)["ok"], false);
}

#[tokio::test]
async fn encrypted_snippets() {
    let h = harness(no_captcha_config());
    let app = &h.router;

    let ciphertext = BASE64_STANDARD.encode(b"opaque ciphertext bytes");
    let crypto = json!({
        "alg": "AES-256-GCM",
        "kdf": "PBKDF2-SHA256",
        "salt": BASE64_STANDARD.encode([7_u8; 16]),
        "iv": BASE64_STANDARD.encode([9_u8; 12]),
        "iterations": 210_000
    });

    let created = create_snippet(
        app,
        &json!({
            "contents": ciphertext,
            "encrypted": true,
            "crypto": crypto,
        }),
    )
    .await;
    let key = created["key"].as_str().unwrap();

    let (status, _, body) = send(app, get(&format!("/api/documents/{key}"))).await;
    assert_eq!(status, StatusCode::OK);
    let document = json_body(&body);
    assert_eq!(document["contents"], ciphertext);
    assert_eq!(document["encrypted"], true);
    assert_eq!(document["crypto"]["alg"], "AES-256-GCM");
    assert_eq!(document["crypto"]["iterations"], 210_000);

    let (status, _, body) = send(app, get(&format!("/api/documents/{key}/raw"))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body, b"This snippet is password protected.");

    // Invalid crypto parameters are rejected with 400.
    let mut bad = crypto.clone();
    bad["alg"] = json!("AES-128-GCM");
    let (status, _, _) = send(
        app,
        json_request(
            Method::POST,
            "/api/documents",
            &json!({ "contents": ciphertext, "encrypted": true, "crypto": bad }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let mut bad = crypto.clone();
    bad["salt"] = json!(BASE64_STANDARD.encode([7_u8; 8]));
    let (status, _, _) = send(
        app,
        json_request(
            Method::POST,
            "/api/documents",
            &json!({ "contents": ciphertext, "encrypted": true, "crypto": bad }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let mut bad = crypto;
    bad["iterations"] = json!(1_000_001);
    let (status, _, _) = send(
        app,
        json_request(
            Method::POST,
            "/api/documents",
            &json!({ "contents": ciphertext, "encrypted": true, "crypto": bad }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn expired_snippets_are_deleted_and_404() {
    let h = harness(Config::default());
    let app = &h.router;
    let key = "expired1";
    let envelope = json!({
        "v": 1,
        "contents": "this is gone",
        "encrypted": false,
        "createdAt": 1,
        "expiresAt": 2
    });
    tokio::fs::write(
        h.storage_path.join(key),
        serde_json::to_vec(&envelope).unwrap(),
    )
    .await
    .unwrap();

    let (status, _, body) = send(app, get(&format!("/api/documents/{key}"))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(json_body(&body)["error"], "File does not exist.");
    assert!(!h.storage_path.join(key).exists());

    // Raw does the same for a freshly staged expired object.
    tokio::fs::write(
        h.storage_path.join(key),
        serde_json::to_vec(&envelope).unwrap(),
    )
    .await
    .unwrap();
    let (status, _, body) = send(app, get(&format!("/api/documents/{key}/raw"))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body, b"File does not exist.");
}

#[tokio::test]
async fn delete_token_errors() {
    let h = harness(Config::default());
    let app = &h.router;

    let (status, _, body) = send(app, get("/api/delete/not-a-token")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        json_body(&body)["error"],
        "Failed to decrypt secret. Snippet not found."
    );

    let missing_token = fastbin::secret::sign(&h.config.server_secret, "missing1");
    let (status, _, body) = send(app, get(&format!("/api/delete/{missing_token}"))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(json_body(&body)["error"], "Snippet not found!");

    let (status, _, body) = send(
        app,
        Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/delete/{missing_token}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(json_body(&body)["error"], "Snippet not found!");
}

#[tokio::test]
async fn invalid_keys_are_404_without_touching_storage() {
    let h = harness(Config::default());
    let app = &h.router;

    for key in ["ABC", "abc-def", "..", "abc.def"] {
        let (status, _, body) = send(app, get(&format!("/api/documents/{key}"))).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "key {key:?}");
        assert_eq!(json_body(&body)["error"], "File does not exist.");
    }
}

#[tokio::test]
async fn api_config_shape() {
    let h = harness(Config::default());
    let (status, headers, body) = send(&h.router, get("/api/config")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CACHE_CONTROL], "no-cache");

    let config = json_body(&body);
    assert_eq!(config["ok"], true);
    assert_eq!(config["version"], "4.0.0");
    assert_eq!(config["captcha"]["enabled"], true);
    assert_eq!(config["captcha"]["endpoint"], "/captcha/");
    assert_eq!(config["limits"]["maxBodyLength"], 500_000);

    let options = config["expiryOptions"].as_array().unwrap();
    assert_eq!(options.len(), 8);
    assert_eq!(options[0]["label"], "no expiry");
    assert_eq!(options[0]["seconds"], Value::Null);
    assert_eq!(options[1]["seconds"], 3600);
    assert_eq!(options[7]["seconds"], 2_592_000);
}

#[tokio::test]
async fn about_uses_readme_and_email_substitution() {
    let dir = tempfile::tempdir().unwrap();
    let readme = dir.path().join("README.md");
    std::fs::write(&readme, "Report abuse to [ABUSE_REPORT_EMAIL].").unwrap();

    let config = Config {
        about_file: readme,
        abuse_report_email: Some("abuse@example.com".to_owned()),
        ..Default::default()
    };
    let h = harness(config);

    let (status, headers, body) = send(&h.router, get("/api/about")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CACHE_CONTROL], "public, max-age=300");
    assert_eq!(
        json_body(&body)["readme"],
        "Report abuse to abuse@example.com."
    );

    // Missing file -> empty readme, still 200.
    let config = Config {
        about_file: PathBuf::from("/nonexistent/README.md"),
        ..Default::default()
    };
    let h = harness(config);
    let (status, _, body) = send(&h.router, get("/api/about")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json_body(&body)["readme"], "");

    // No ABUSE_REPORT_EMAIL -> the placeholder replacement is explicit.
    let readme = dir.path().join("REPORT.md");
    std::fs::write(&readme, "Contact: [ABUSE_REPORT_EMAIL]").unwrap();
    let config = Config {
        about_file: readme,
        ..Default::default()
    };
    let h = harness(config);
    let (_, _, body) = send(&h.router, get("/api/about")).await;
    assert_eq!(json_body(&body)["readme"], "Contact: [EMAIL NOT PROVIDED]");
}

#[tokio::test]
async fn healthz_and_json_404() {
    let h = harness(Config::default());
    let app = &h.router;

    let (status, _, body) = send(app, get("/healthz")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json_body(&body), json!({ "ok": true }));

    let (status, headers, body) = send(app, get("/api/nope")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(headers[header::CONTENT_TYPE], "application/json");
    assert_eq!(
        json_body(&body),
        json!({ "ok": false, "error": "Not found." })
    );

    let (status, _, _) = send(app, get("/api/documents/x/unknown")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

fn write_dist(dist: &std::path::Path) {
    std::fs::create_dir_all(dist.join("assets")).unwrap();
    std::fs::write(
        dist.join("index.html"),
        "<!doctype html><html><body>fastbin index</body></html>",
    )
    .unwrap();
    std::fs::write(dist.join("assets/app-abc.js"), "console.log('plain');").unwrap();
    std::fs::write(dist.join("robots.txt"), "User-agent: *\n").unwrap();
}

#[tokio::test]
async fn static_files_cache_and_spa_fallback() {
    let dist = tempfile::tempdir().unwrap();
    write_dist(dist.path());

    let config = Config {
        dist_dir: dist.path().to_path_buf(),
        ..Default::default()
    };
    let h = harness(config);
    let app = &h.router;

    // Root index, no-cache.
    let (status, headers, body) = send(app, get("/")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    assert_eq!(headers[header::CACHE_CONTROL], "no-cache");
    assert!(String::from_utf8_lossy(&body).contains("fastbin index"));

    // Other root static files are also no-cache.
    let (status, headers, _) = send(app, get("/robots.txt")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CACHE_CONTROL], "no-cache");

    // SPA route falls back to index.html.
    let (status, headers, body) = send(app, get("/abc123.js")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CACHE_CONTROL], "no-cache");
    assert!(String::from_utf8_lossy(&body).contains("fastbin index"));

    // Assets are immutable and served as plain files (no precompressed
    // variants are built or negotiated).
    let (status, headers, body) = send(
        app,
        Request::builder()
            .method(Method::GET)
            .uri("/assets/app-abc.js")
            .header(header::ACCEPT_ENCODING, "br, gzip")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers[header::CACHE_CONTROL],
        "public, max-age=31536000, immutable"
    );
    assert_eq!(headers.get(header::CONTENT_ENCODING), None);
    assert_eq!(body, b"console.log('plain');");

    // Missing assets do not SPA-fall back.
    let (status, _, _) = send(app, get("/assets/missing.js")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Security headers apply globally.
    let (_, headers, _) = send(app, get("/")).await;
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(
        headers[header::REFERRER_POLICY],
        "strict-origin-when-cross-origin"
    );
}

#[tokio::test]
async fn captcha_can_be_disabled() {
    let h = harness(no_captcha_config());
    let app = &h.router;

    let (status, _, _) = send(
        app,
        Request::builder()
            .method(Method::POST)
            .uri("/captcha/challenge")
            .header(header::REFERER, "http://localhost")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Creating without a captcha token succeeds when captcha is disabled.
    let created = create_snippet(app, &json!({ "contents": "no captcha" })).await;
    assert_eq!(created["ok"], true);
}

#[tokio::test]
async fn captcha_enabled_flow_and_single_use_tokens() {
    let config = Config {
        captcha_enabled: true,
        captcha_count: 4,
        captcha_size: 16,
        captcha_difficulty: 0,
        ..Default::default()
    };
    let h = harness(config);
    let app = &h.router;

    let (_, _, body) = send(app, get("/api/config")).await;
    assert_eq!(json_body(&body)["captcha"]["enabled"], true);

    let (status, _, body) = send(
        app,
        Request::builder()
            .method(Method::POST)
            .uri("/captcha/challenge")
            .header(header::REFERER, "http://localhost")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let challenge = json_body(&body);
    assert_eq!(challenge["challenge"]["c"], 4);
    assert_eq!(challenge["challenge"]["d"], 0);
    let challenge_token = challenge["token"].as_str().unwrap();

    let (status, _, body) = send(
        app,
        Request::builder()
            .method(Method::POST)
            .uri("/captcha/redeem")
            .header(header::REFERER, "http://localhost")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::to_vec(&json!({
                    "token": challenge_token,
                    "solutions": [0, 0, 0, 0]
                }))
                .unwrap(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let redeemed = json_body(&body);
    assert_eq!(redeemed["success"], true);
    let captcha_token = redeemed["token"].as_str().unwrap().to_owned();

    // Missing token -> 403.
    let (status, _, body) = send(
        app,
        json_request(
            Method::POST,
            "/api/documents",
            &json!({ "contents": "without captcha" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        json_body(&body)["error"],
        "Captcha verification failed. Please try again."
    );

    let create_with_token = |token: &str| {
        Request::builder()
            .method(Method::POST)
            .uri("/api/documents")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ORIGIN, "http://localhost")
            .header("x-captcha-token", token)
            .body(Body::from(
                serde_json::to_vec(&json!({ "contents": "with captcha" })).unwrap(),
            ))
            .unwrap()
    };

    let (status, _, body) = send(app, create_with_token(&captcha_token)).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));

    // A captcha token can only be consumed once.
    let (status, _, _) = send(app, create_with_token(&captcha_token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}
