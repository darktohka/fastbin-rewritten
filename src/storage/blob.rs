//! Vercel Blob storage (v3 API, API version 13).
//!
//! There is no official Rust crate, so this is a small `reqwest` client for
//! the four operations fastbin needs: upload, stat, download and delete.

use async_trait::async_trait;
use bytes::Bytes;
use reqwest::{Client, Method, Response, StatusCode};

use super::{BlobAccess, Storage, StorageResult, percent_encode_all};
use crate::error::StorageError;

const API_VERSION: &str = "13";
const DEFAULT_API_URL: &str = "https://vercel.com/api/blob";

/// Extract the store id from a `vercel_blob_rw_<storeId>_<secret>` token.
pub fn parse_store_id(token: &str) -> Option<String> {
    let parts = token.split('_').collect::<Vec<_>>();
    if parts.len() < 5 || parts[0] != "vercel" || parts[1] != "blob" || parts[2] != "rw" {
        return None;
    }

    let store_id = parts[3];
    let store_id = store_id.strip_prefix("store_").unwrap_or(store_id);
    if store_id.is_empty() {
        None
    } else {
        Some(store_id.to_owned())
    }
}

pub struct BlobStorage {
    client: Client,
    token: String,
    store_id: Option<String>,
    access: BlobAccess,
    store_base: String,
    api_base: String,
}

impl BlobStorage {
    pub fn new(
        client: Client,
        token: String,
        store_id: Option<String>,
        access: BlobAccess,
        store_url: Option<String>,
        api_url: Option<String>,
    ) -> StorageResult<Self> {
        let store_base = match store_url {
            Some(url) if !url.trim().is_empty() => url.trim_end_matches('/').to_owned(),
            _ => {
                let store_id = store_id.as_deref().ok_or_else(|| {
                    StorageError::Config(
                        "BLOB_STORE_ID (or BLOB_STORE_URL) must be set when the token has no store id"
                            .to_owned(),
                    )
                })?;
                format!(
                    "https://{}.{}.blob.vercel-storage.com",
                    store_id,
                    access.as_str()
                )
            }
        };

        let api_base = api_url
            .filter(|url| !url.trim().is_empty())
            .map(|url| url.trim_end_matches('/').to_owned())
            .unwrap_or_else(|| DEFAULT_API_URL.to_owned());

        Ok(Self {
            client,
            token,
            store_id,
            access,
            store_base,
            api_base,
        })
    }

    fn authorized(&self, method: Method, url: String) -> reqwest::RequestBuilder {
        let mut request = self
            .client
            .request(method, url)
            .header("authorization", format!("Bearer {}", self.token))
            .header("x-api-version", API_VERSION);

        if let Some(store_id) = &self.store_id {
            request = request.header("x-vercel-blob-store-id", store_id);
        }

        request
    }

    async fn send(
        &self,
        method: Method,
        url: String,
        body: Option<Bytes>,
    ) -> StorageResult<Response> {
        let mut request = self.authorized(method, url);

        if let Some(body) = body {
            request = request
                .header("x-content-type", "text/plain")
                .header("x-add-random-suffix", "0")
                .header("x-allow-overwrite", "1")
                .header("x-content-length", body.len().to_string())
                .header("x-vercel-blob-access", self.access.as_str())
                .header(reqwest::header::CONTENT_TYPE, "text/plain")
                .body(body);
        }

        request.send().await.map_err(StorageError::from)
    }

    fn upload_url(&self, key: &str) -> String {
        format!("{}?pathname={}", self.api_base, percent_encode_all(key))
    }
}

async fn status_error(response: Response) -> StorageError {
    let status = response.status().as_u16();
    let body = response.text().await.unwrap_or_default();
    StorageError::Status {
        status,
        body: body.chars().take(512).collect(),
    }
}

#[async_trait]
impl Storage for BlobStorage {
    async fn create(&self, key: &str, data: Bytes) -> StorageResult<()> {
        let response = self
            .send(Method::PUT, self.upload_url(key), Some(data))
            .await?;

        if response.status().is_success() {
            Ok(())
        } else {
            Err(status_error(response).await)
        }
    }

    async fn get(&self, key: &str) -> StorageResult<Option<Bytes>> {
        let url = format!("{}/{}", self.store_base, percent_encode_all(key));
        let response = self.authorized(Method::GET, url).send().await?;

        if response.status().is_success() {
            Ok(Some(response.bytes().await?))
        } else if response.status() == StatusCode::NOT_FOUND {
            Ok(None)
        } else {
            Err(status_error(response).await)
        }
    }

    async fn exists(&self, key: &str) -> StorageResult<bool> {
        let url = format!("{}?url={}", self.api_base, percent_encode_all(key));
        let response = self.authorized(Method::GET, url).send().await?;

        match response.status() {
            status if status.is_success() => Ok(true),
            StatusCode::NOT_FOUND => Ok(false),
            _ => Err(status_error(response).await),
        }
    }

    async fn delete(&self, key: &str) -> StorageResult<bool> {
        let url = format!("{}/delete", self.api_base);
        let blob_url = format!("{}/{}", self.store_base, percent_encode_all(key));
        let response = self
            .authorized(Method::POST, url)
            .json(&serde_json::json!({ "urls": [blob_url] }))
            .send()
            .await?;

        match response.status() {
            status if status.is_success() => Ok(true),
            StatusCode::NOT_FOUND => Ok(true),
            _ => Err(status_error(response).await),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_store_ids() {
        assert_eq!(
            parse_store_id("vercel_blob_rw_abc123_secret"),
            Some("abc123".to_owned())
        );
        assert_eq!(
            parse_store_id("vercel_blob_rw_store_abc123_secret"),
            Some("store".to_owned())
        );
        assert_eq!(parse_store_id("not-a-token"), None);
        assert_eq!(parse_store_id("vercel_blob_rw__secret"), None);
    }

    #[test]
    fn builds_store_base_from_id() {
        let storage = BlobStorage::new(
            reqwest::Client::new(),
            "vercel_blob_rw_abc_secret".to_owned(),
            Some("abc".to_owned()),
            BlobAccess::Private,
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            storage.store_base,
            "https://abc.private.blob.vercel-storage.com"
        );
        assert_eq!(storage.api_base, DEFAULT_API_URL);
    }

    #[test]
    fn requires_a_store_base_without_an_id() {
        let result = BlobStorage::new(
            reqwest::Client::new(),
            "token".to_owned(),
            None,
            BlobAccess::Public,
            None,
            None,
        );
        assert!(result.is_err());

        let storage = BlobStorage::new(
            reqwest::Client::new(),
            "token".to_owned(),
            None,
            BlobAccess::Public,
            Some("http://127.0.0.1:1/store".to_owned()),
            Some("http://127.0.0.1:1/api".to_owned()),
        )
        .unwrap();
        assert_eq!(storage.store_base, "http://127.0.0.1:1/store");
    }
}
