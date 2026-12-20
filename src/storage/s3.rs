//! S3-compatible storage (AWS S3 and Cloudflare R2).
//!
//! Requests use path-style URLs (`{endpoint}/{bucket}/{key}`) and SigV4
//! signatures produced by [`super::sigv4`]. The same implementation serves R2;
//! only the endpoint and the `auto` region differ.

use std::time::SystemTime;

use async_trait::async_trait;
use bytes::Bytes;
use reqwest::{Client, Method, Response, StatusCode};
use url::Url;

use super::sigv4::{EMPTY_BODY_SHA256, amz_timestamp, sha256_hex, sign_request};
use super::{Storage, StorageResult};
use crate::error::StorageError;

const CONTENT_TYPE_PLAIN: &str = "text/plain";

/// S3-compatible object store.
pub struct S3Storage {
    client: Client,
    endpoint: String,
    bucket: String,
    region: String,
    access_key_id: String,
    secret_access_key: String,
}

impl S3Storage {
    pub fn new(
        client: Client,
        endpoint: String,
        bucket: String,
        region: String,
        access_key_id: String,
        secret_access_key: String,
    ) -> Self {
        Self {
            client,
            endpoint: endpoint.trim_end_matches('/').to_owned(),
            bucket,
            region,
            access_key_id,
            secret_access_key,
        }
    }

    fn object_url(&self, key: &str) -> StorageResult<Url> {
        let url = format!(
            "{}/{}/{}",
            self.endpoint,
            super::percent_encode_all(&self.bucket),
            super::percent_encode_all(key)
        );
        Url::parse(&url).map_err(|error| StorageError::Invalid(format!("invalid S3 URL: {error}")))
    }

    async fn send(
        &self,
        method: Method,
        key: &str,
        body: Option<Bytes>,
        content_type: Option<&str>,
    ) -> StorageResult<Response> {
        let url = self.object_url(key)?;
        let payload_hash = match &body {
            Some(data) => sha256_hex(data),
            None => EMPTY_BODY_SHA256.to_owned(),
        };
        let amz_date = amz_timestamp(SystemTime::now());

        let mut extra_headers: Vec<(&str, &str)> = Vec::new();
        if let Some(content_type) = content_type {
            extra_headers.push(("content-type", content_type));
        }

        let authorization = sign_request(
            method.as_str(),
            &url,
            &extra_headers,
            &payload_hash,
            &self.access_key_id,
            &self.secret_access_key,
            &self.region,
            "s3",
            &amz_date,
        );

        let mut request = self
            .client
            .request(method, url)
            .header("x-amz-content-sha256", payload_hash)
            .header("x-amz-date", amz_date)
            .header("authorization", authorization);

        if let Some(content_type) = content_type {
            request = request.header(reqwest::header::CONTENT_TYPE, content_type);
        }
        if let Some(body) = body {
            request = request.body(body);
        }

        request.send().await.map_err(StorageError::from)
    }
}

/// Read a small error body for diagnostics without hiding the status code.
async fn error_body(response: Response) -> String {
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    let body = body.trim();
    if body.is_empty() {
        format!("HTTP {status}")
    } else {
        format!("HTTP {status}: {}", truncate(body, 512))
    }
}

fn truncate(value: &str, max: usize) -> String {
    if value.len() <= max {
        value.to_owned()
    } else {
        let mut end = max;
        while !value.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}…", &value[..end])
    }
}

fn is_missing_response(status: StatusCode, body: &str) -> bool {
    status == StatusCode::NOT_FOUND || body.contains("<Code>NoSuchKey</Code>")
}

#[async_trait]
impl Storage for S3Storage {
    async fn create(&self, key: &str, data: Bytes) -> StorageResult<()> {
        let response = self
            .send(Method::PUT, key, Some(data), Some(CONTENT_TYPE_PLAIN))
            .await?;

        if response.status().is_success() {
            Ok(())
        } else {
            Err(StorageError::Status {
                status: response.status().as_u16(),
                body: error_body(response).await,
            })
        }
    }

    async fn get(&self, key: &str) -> StorageResult<Option<Bytes>> {
        let response = self.send(Method::GET, key, None, None).await?;
        let status = response.status();

        if status.is_success() {
            return Ok(Some(response.bytes().await?));
        }

        let body = response.text().await.unwrap_or_default();
        if is_missing_response(status, &body) {
            Ok(None)
        } else {
            Err(StorageError::Status {
                status: status.as_u16(),
                body: truncate(body.trim(), 512),
            })
        }
    }

    async fn exists(&self, key: &str) -> StorageResult<bool> {
        let response = self.send(Method::HEAD, key, None, None).await?;
        match response.status() {
            status if status.is_success() => Ok(true),
            StatusCode::NOT_FOUND => Ok(false),
            status => Err(StorageError::Status {
                status: status.as_u16(),
                body: error_body(response).await,
            }),
        }
    }

    async fn delete(&self, key: &str) -> StorageResult<bool> {
        let response = self.send(Method::DELETE, key, None, None).await?;
        match response.status() {
            status if status.is_success() => Ok(true),
            StatusCode::NOT_FOUND => Ok(true),
            status => Err(StorageError::Status {
                status: status.as_u16(),
                body: error_body(response).await,
            }),
        }
    }
}
