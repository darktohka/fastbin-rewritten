//! Integration tests for the remote storage backends against one local mock
//! HTTP server. The mock emulates S3 path-style requests, the Google Cloud
//! Storage JSON API and the Vercel Blob API; no real network calls are made.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::Response;
use bytes::Bytes;
use fastbin::storage::firebase::ServiceAccount;
use fastbin::storage::sigv4;
use fastbin::storage::{BlobAccess, StorageConfig};
use serde_json::{Value, json};

const KEY: &str = "testkey123";
const BODY: &[u8] = b"storage backend roundtrip body";

#[derive(Clone, Default)]
struct MockState {
    inner: Arc<Mutex<MockInner>>,
}

#[derive(Default)]
struct MockInner {
    objects: HashMap<String, Bytes>,
    requests: Vec<RecordedRequest>,
}

#[derive(Clone)]
struct RecordedRequest {
    method: Method,
    path: String,
    query: Option<String>,
    headers: HeaderMap,
    body: Bytes,
}

impl MockState {
    fn record(&self, request: RecordedRequest) {
        self.inner.lock().unwrap().requests.push(request);
    }

    fn get(&self, key: &str) -> Option<Bytes> {
        self.inner.lock().unwrap().objects.get(key).cloned()
    }

    fn put(&self, key: &str, value: Bytes) {
        self.inner
            .lock()
            .unwrap()
            .objects
            .insert(key.to_owned(), value);
    }

    fn remove(&self, key: &str) -> bool {
        self.inner.lock().unwrap().objects.remove(key).is_some()
    }

    fn requests(&self) -> Vec<RecordedRequest> {
        self.inner.lock().unwrap().requests.clone()
    }
}

fn query_param(query: Option<&str>, name: &str) -> Option<String> {
    url::form_urlencoded::parse(query?.as_bytes())
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

fn reply(status: StatusCode, body: impl Into<Body>) -> Response {
    Response::builder()
        .status(status)
        .body(body.into())
        .unwrap()
}

async fn mock_handler(State(state): State<MockState>, request: Request) -> Response {
    let method = request.method().clone();
    let uri = request.uri().clone();
    let headers = request.headers().clone();
    let body = to_bytes(request.into_body(), usize::MAX).await.unwrap();
    let path = uri.path().to_owned();
    let query = uri.query().map(str::to_owned);

    state.record(RecordedRequest {
        method: method.clone(),
        path: path.clone(),
        query: query.clone(),
        headers,
        body: body.clone(),
    });

    // --- Google OAuth token endpoint -----------------------------------
    if path == "/token" && method == Method::POST {
        return reply(
            StatusCode::OK,
            Body::from(
                serde_json::to_vec(&json!({
                    "access_token": "mock-access-token",
                    "expires_in": 3600,
                    "token_type": "Bearer"
                }))
                .unwrap(),
            ),
        );
    }

    // --- Google Cloud Storage JSON API ---------------------------------
    if path.starts_with("/upload/storage/v1/b/") && path.ends_with("/o") && method == Method::POST {
        let name = query_param(query.as_deref(), "name").unwrap_or_default();
        state.put(&format!("gcs:{name}"), body);
        return reply(
            StatusCode::OK,
            Body::from(json!({ "name": name }).to_string()),
        );
    }

    if let Some(rest) = path.strip_prefix("/storage/v1/b/") {
        let Some((bucket, object)) = rest.split_once("/o/") else {
            return reply(StatusCode::NOT_FOUND, Body::empty());
        };
        if bucket != "testbucket" {
            return reply(StatusCode::NOT_FOUND, Body::empty());
        }
        let storage_key = format!("gcs:{object}");

        return match method {
            Method::GET => {
                if query_param(query.as_deref(), "fields").as_deref() == Some("name") {
                    if state.get(&storage_key).is_some() {
                        reply(
                            StatusCode::OK,
                            Body::from(json!({ "name": object }).to_string()),
                        )
                    } else {
                        reply(StatusCode::NOT_FOUND, Body::empty())
                    }
                } else if query_param(query.as_deref(), "alt").as_deref() == Some("media") {
                    match state.get(&storage_key) {
                        Some(data) => reply(StatusCode::OK, Body::from(data)),
                        None => reply(StatusCode::NOT_FOUND, Body::empty()),
                    }
                } else {
                    reply(StatusCode::BAD_REQUEST, Body::empty())
                }
            }
            Method::DELETE => {
                state.remove(&storage_key);
                reply(StatusCode::NO_CONTENT, Body::empty())
            }
            _ => reply(StatusCode::METHOD_NOT_ALLOWED, Body::empty()),
        };
    }

    // --- Vercel Blob API ------------------------------------------------
    if path == "/api/blob" {
        match method {
            Method::PUT => {
                let key = query_param(query.as_deref(), "pathname").unwrap_or_default();
                state.put(&format!("blob:{key}"), body);
                reply(
                    StatusCode::OK,
                    Body::from(json!({ "pathname": key }).to_string()),
                )
            }
            Method::GET => {
                let key = query_param(query.as_deref(), "url").unwrap_or_default();
                if state.get(&format!("blob:{key}")).is_some() {
                    reply(StatusCode::OK, Body::from("{}"))
                } else {
                    reply(StatusCode::NOT_FOUND, Body::empty())
                }
            }
            _ => reply(StatusCode::METHOD_NOT_ALLOWED, Body::empty()),
        }
    } else if path == "/api/blob/delete" && method == Method::POST {
        let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        for url in parsed["urls"].as_array().into_iter().flatten() {
            let url = url.as_str().unwrap_or_default();
            if let Some(key) = url.rsplit('/').next() {
                state.remove(&format!("blob:{key}"));
            }
        }
        reply(StatusCode::OK, Body::from("{}"))
    } else if let Some(key) = path.strip_prefix("/store/") {
        if method == Method::GET {
            match state.get(&format!("blob:{key}")) {
                Some(data) => reply(StatusCode::OK, Body::from(data)),
                None => reply(StatusCode::NOT_FOUND, Body::empty()),
            }
        } else {
            reply(StatusCode::METHOD_NOT_ALLOWED, Body::empty())
        }
    } else {
        // --- S3 path-style: /{bucket}/{key} -----------------------------
        let Some((bucket, key)) = path.trim_start_matches('/').split_once('/') else {
            return reply(StatusCode::NOT_FOUND, Body::empty());
        };
        if !matches!(bucket, "s3bucket" | "r2bucket") {
            return reply(StatusCode::NOT_FOUND, Body::empty());
        }
        let storage_key = format!("s3:{bucket}:{key}");

        match method {
            Method::PUT => {
                state.put(&storage_key, body);
                reply(StatusCode::OK, Body::empty())
            }
            Method::GET => match state.get(&storage_key) {
                Some(data) => reply(StatusCode::OK, Body::from(data)),
                None => reply(StatusCode::NOT_FOUND, Body::empty()),
            },
            Method::HEAD => {
                if state.get(&storage_key).is_some() {
                    reply(StatusCode::OK, Body::empty())
                } else {
                    reply(StatusCode::NOT_FOUND, Body::empty())
                }
            }
            Method::DELETE => {
                state.remove(&storage_key);
                reply(StatusCode::NO_CONTENT, Body::empty())
            }
            _ => reply(StatusCode::METHOD_NOT_ALLOWED, Body::empty()),
        }
    }
}

async fn spawn_mock() -> (MockState, String, tokio::task::JoinHandle<()>) {
    let state = MockState::default();
    let router = Router::new()
        .fallback(mock_handler)
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    (state, format!("http://{address}"), handle)
}

async fn roundtrip(storage: &dyn fastbin::storage::Storage) {
    assert!(!storage.exists(KEY).await.unwrap());
    assert_eq!(storage.get(KEY).await.unwrap(), None);

    storage.create(KEY, Bytes::from_static(BODY)).await.unwrap();
    assert!(storage.exists(KEY).await.unwrap());
    assert_eq!(
        storage.get(KEY).await.unwrap().unwrap(),
        Bytes::from_static(BODY)
    );

    assert!(storage.delete(KEY).await.unwrap());
    assert!(!storage.exists(KEY).await.unwrap());
    assert_eq!(storage.get(KEY).await.unwrap(), None);
    assert!(
        storage.delete(KEY).await.unwrap(),
        "delete must be idempotent"
    );
}

#[tokio::test]
async fn remote_backends_roundtrip_against_mock() {
    let (mock, base, server) = spawn_mock().await;

    // --- S3 -------------------------------------------------------------
    let s3 = StorageConfig::S3 {
        endpoint: base.clone(),
        region: "us-east-1".to_owned(),
        access_key_id: "TESTACCESSKEY".to_owned(),
        secret_access_key: "test-secret-key".to_owned(),
        bucket: "s3bucket".to_owned(),
    }
    .build()
    .unwrap();
    roundtrip(s3.as_ref()).await;

    let s3_requests = mock
        .requests()
        .into_iter()
        .filter(|request| request.path.starts_with("/s3bucket/"))
        .collect::<Vec<_>>();
    assert!(s3_requests.len() >= 8, "expected several S3 requests");

    for request in &s3_requests {
        assert_eq!(request.path, format!("/s3bucket/{KEY}"));
        let authorization = request.headers["authorization"].to_str().unwrap();
        assert!(
            authorization.starts_with("AWS4-HMAC-SHA256 Credential=TESTACCESSKEY/"),
            "unexpected authorization: {authorization}"
        );
        assert!(authorization.contains("/us-east-1/s3/aws4_request"));
        let expected_signed_headers = if request.method == Method::PUT {
            "SignedHeaders=content-type;host;x-amz-content-sha256;x-amz-date"
        } else {
            "SignedHeaders=host;x-amz-content-sha256;x-amz-date"
        };
        assert!(
            authorization.contains(expected_signed_headers),
            "unexpected signed headers: {authorization}"
        );
        assert_eq!(
            request.headers["x-amz-content-sha256"].to_str().unwrap(),
            if request.method == Method::PUT {
                sigv4::sha256_hex(&request.body)
            } else {
                sigv4::EMPTY_BODY_SHA256.to_owned()
            }
        );
    }

    let s3_put = s3_requests
        .iter()
        .find(|request| request.method == Method::PUT)
        .expect("S3 PUT missing");
    assert_eq!(s3_put.headers["content-type"], "text/plain");
    assert_eq!(s3_put.body, Bytes::from_static(BODY));

    // --- R2 (same S3 client, `auto` region) -----------------------------
    let r2 = StorageConfig::R2 {
        endpoint: base.clone(),
        access_key_id: "R2ACCESSKEY".to_owned(),
        secret_access_key: "r2-secret".to_owned(),
        bucket: "r2bucket".to_owned(),
    }
    .build()
    .unwrap();
    roundtrip(r2.as_ref()).await;

    let r2_requests = mock
        .requests()
        .into_iter()
        .filter(|request| request.path.starts_with("/r2bucket/"))
        .collect::<Vec<_>>();
    assert!(!r2_requests.is_empty());
    for request in &r2_requests {
        let authorization = request.headers["authorization"].to_str().unwrap();
        assert!(
            authorization.contains("/auto/s3/aws4_request"),
            "R2 signature must use the auto region: {authorization}"
        );
        assert!(authorization.starts_with("AWS4-HMAC-SHA256 Credential=R2ACCESSKEY/"));
    }

    // --- Firebase (GCS JSON API with a signed service-account JWT) ------
    let service_account = ServiceAccount {
        client_email: "fastbin@fastbin-test.iam.gserviceaccount.com".to_owned(),
        private_key: include_str!("fixtures/test_service_account.pem").to_owned(),
        token_uri: format!("{base}/token"),
    };
    let firebase = StorageConfig::Firebase {
        service_account,
        bucket: "testbucket".to_owned(),
        storage_base_url: Some(base.clone()),
    }
    .build()
    .unwrap();
    roundtrip(firebase.as_ref()).await;

    let requests = mock.requests();
    let token_request = requests
        .iter()
        .find(|request| request.path == "/token")
        .expect("firebase token request missing");
    let token_form = String::from_utf8_lossy(&token_request.body);
    assert!(
        token_form.contains("grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer")
    );
    assert!(token_form.contains("assertion="));

    let firebase_upload = requests
        .iter()
        .find(|request| {
            request
                .path
                .starts_with("/upload/storage/v1/b/testbucket/o")
        })
        .expect("firebase upload missing");
    assert_eq!(
        firebase_upload
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok()),
        Some("Bearer mock-access-token")
    );
    assert_eq!(
        query_param(firebase_upload.query.as_deref(), "name").as_deref(),
        Some(KEY)
    );
    assert_eq!(firebase_upload.body, Bytes::from_static(BODY));

    let firebase_read = requests
        .iter()
        .find(|request| {
            request.method == Method::GET
                && request.path == format!("/storage/v1/b/testbucket/o/{KEY}")
                && query_param(request.query.as_deref(), "alt").as_deref() == Some("media")
        })
        .expect("firebase media read missing");
    assert_eq!(
        firebase_read.headers["authorization"].to_str().unwrap(),
        "Bearer mock-access-token"
    );

    // --- Vercel Blob -----------------------------------------------------
    let blob = StorageConfig::VercelBlob {
        token: "vercel_blob_rw_teststore_secret".to_owned(),
        store_id: Some("teststore".to_owned()),
        access: BlobAccess::Public,
        store_url: Some(format!("{base}/store")),
        api_url: Some(format!("{base}/api/blob")),
    }
    .build()
    .unwrap();
    roundtrip(blob.as_ref()).await;

    let requests = mock.requests();
    let blob_create = requests
        .iter()
        .find(|request| request.method == Method::PUT && request.path == "/api/blob")
        .expect("blob upload missing");
    assert_eq!(
        query_param(blob_create.query.as_deref(), "pathname").as_deref(),
        Some(KEY)
    );
    assert_eq!(
        blob_create.headers["authorization"].to_str().unwrap(),
        "Bearer vercel_blob_rw_teststore_secret"
    );
    assert_eq!(blob_create.headers["x-api-version"], "13");
    assert_eq!(blob_create.headers["x-vercel-blob-store-id"], "teststore");
    assert_eq!(blob_create.headers["x-vercel-blob-access"], "public");
    assert_eq!(blob_create.headers["x-content-type"], "text/plain");
    assert_eq!(blob_create.headers["x-add-random-suffix"], "0");
    assert_eq!(blob_create.headers["x-allow-overwrite"], "1");
    assert_eq!(blob_create.body, Bytes::from_static(BODY));

    let blob_exists = requests
        .iter()
        .find(|request| {
            request.method == Method::GET
                && request.path == "/api/blob"
                && query_param(request.query.as_deref(), "url").as_deref() == Some(KEY)
        })
        .expect("blob stat missing");
    assert_eq!(blob_exists.headers["x-api-version"], "13");

    let blob_delete = requests
        .iter()
        .find(|request| request.method == Method::POST && request.path == "/api/blob/delete")
        .expect("blob delete missing");
    let delete_body: Value = serde_json::from_slice(&blob_delete.body).unwrap();
    assert_eq!(
        delete_body["urls"][0],
        format!("{base}/store/{KEY}"),
        "delete must send the full blob URL"
    );

    server.abort();
}
