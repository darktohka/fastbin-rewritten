//! Storage backends.
//!
//! All backends implement the object-safe [`Storage`] trait. Remote backends
//! share one [`reqwest::Client`] per process. Override variables used by tests
//! (`FIREBASE_STORAGE_BASE_URL`, `BLOB_STORE_URL`, `BLOB_API_URL`) are parsed
//! into [`StorageConfig`] here, never read inside the clients themselves.

pub mod blob;
pub mod file;
pub mod firebase;
pub mod s3;
pub mod sigv4;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use reqwest::Client;

use crate::config::{optional_env, require_env};
use crate::error::StorageError;
use firebase::ServiceAccount;

/// Result alias used by storage implementations.
pub type StorageResult<T> = Result<T, StorageError>;

#[async_trait]
pub trait Storage: Send + Sync {
    /// Create (or overwrite) an object.
    async fn create(&self, key: &str, data: Bytes) -> StorageResult<()>;
    /// Fetch an object; `None` when it does not exist.
    async fn get(&self, key: &str) -> StorageResult<Option<Bytes>>;
    /// Check for an object without downloading it.
    async fn exists(&self, key: &str) -> StorageResult<bool>;
    /// Delete an object. Returns `Ok(true)` even when it was already gone.
    async fn delete(&self, key: &str) -> StorageResult<bool>;
}

/// Vercel Blob store access level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlobAccess {
    Public,
    Private,
}

impl BlobAccess {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Private => "private",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "public" | "" => Ok(Self::Public),
            "private" => Ok(Self::Private),
            other => Err(format!(
                "BLOB_ACCESS must be \"public\" or \"private\", got {other:?}"
            )),
        }
    }
}

/// Storage backend configuration.
#[derive(Debug, Clone)]
pub enum StorageConfig {
    File {
        location: PathBuf,
    },
    S3 {
        endpoint: String,
        region: String,
        access_key_id: String,
        secret_access_key: String,
        bucket: String,
    },
    R2 {
        endpoint: String,
        access_key_id: String,
        secret_access_key: String,
        bucket: String,
    },
    Firebase {
        service_account: ServiceAccount,
        bucket: String,
        /// Test-only override for `https://storage.googleapis.com`.
        storage_base_url: Option<String>,
    },
    VercelBlob {
        token: String,
        store_id: Option<String>,
        access: BlobAccess,
        /// Test-only override for `https://{storeId}.{access}.blob.vercel-storage.com`.
        store_url: Option<String>,
        /// Test-only override for `https://vercel.com/api/blob`.
        api_url: Option<String>,
    },
}

impl StorageConfig {
    /// Human-readable strategy name for startup logs.
    pub fn name(&self) -> &'static str {
        match self {
            Self::File { .. } => "file",
            Self::S3 { .. } => "s3",
            Self::R2 { .. } => "r2",
            Self::Firebase { .. } => "firebase",
            Self::VercelBlob { .. } => "vercel-blob",
        }
    }

    /// Build the configuration from environment variables.
    pub fn from_env() -> Result<Self, String> {
        let strategy = optional_env("STORAGE_STRATEGY")
            .unwrap_or_else(|| "file".to_owned())
            .to_ascii_lowercase();

        match strategy.as_str() {
            "file" => Ok(Self::File {
                location: PathBuf::from(
                    optional_env("FILE_STORAGE_LOCATION").unwrap_or_else(|| "./storage".to_owned()),
                ),
            }),
            "s3" => Ok(Self::S3 {
                endpoint: require_env("S3_ENDPOINT")?,
                region: require_env("S3_REGION")?,
                access_key_id: require_env("S3_ACCESS_KEY_ID")?,
                secret_access_key: require_env("S3_SECRET_ACCESS_KEY")?,
                bucket: require_env("S3_BUCKET_NAME")?,
            }),
            "r2" => {
                let account_id = require_env("R2_ACCOUNT_ID")?;
                Ok(Self::R2 {
                    endpoint: format!("https://{account_id}.r2.cloudflarestorage.com"),
                    access_key_id: require_env("R2_ACCESS_KEY_ID")?,
                    secret_access_key: require_env("R2_SECRET_ACCESS_KEY")?,
                    bucket: require_env("R2_BUCKET_NAME")?,
                })
            }
            "firebase" => {
                let service_account = crate::config::service_account_from_env()?;
                let bucket =
                    crate::config::normalize_firebase_bucket(&require_env("FIREBASE_BUCKET")?);
                Ok(Self::Firebase {
                    service_account,
                    bucket,
                    storage_base_url: optional_env("FIREBASE_STORAGE_BASE_URL"),
                })
            }
            "vercel-blob" | "vercel_blob" | "blob" => {
                let token = require_env("BLOB_READ_WRITE_TOKEN")?;
                let store_id =
                    blob::parse_store_id(&token).or_else(|| optional_env("BLOB_STORE_ID"));
                let access = BlobAccess::parse(
                    &optional_env("BLOB_ACCESS").unwrap_or_else(|| "public".to_owned()),
                )?;
                let store_url = optional_env("BLOB_STORE_URL");
                let api_url = optional_env("BLOB_API_URL");

                if store_id.is_none() && store_url.is_none() {
                    return Err(
                        "BLOB_READ_WRITE_TOKEN does not contain a store id; set BLOB_STORE_ID (or BLOB_STORE_URL in tests)"
                            .to_owned(),
                    );
                }

                Ok(Self::VercelBlob {
                    token,
                    store_id,
                    access,
                    store_url,
                    api_url,
                })
            }
            other => Err(format!(
                "STORAGE_STRATEGY must be one of file, s3, r2, firebase, vercel-blob (got {other:?})"
            )),
        }
    }

    /// Instantiate the backend. The shared HTTP client is created here.
    pub fn build(&self) -> StorageResult<Arc<dyn Storage>> {
        match self {
            Self::File { location } => {
                std::fs::create_dir_all(location)?;
                Ok(Arc::new(file::FileStorage::new(location.clone())))
            }
            Self::S3 {
                endpoint,
                region,
                access_key_id,
                secret_access_key,
                bucket,
            } => Ok(Arc::new(s3::S3Storage::new(
                http_client()?,
                endpoint.clone(),
                bucket.clone(),
                region.clone(),
                access_key_id.clone(),
                secret_access_key.clone(),
            ))),
            Self::R2 {
                endpoint,
                access_key_id,
                secret_access_key,
                bucket,
            } => Ok(Arc::new(s3::S3Storage::new(
                http_client()?,
                endpoint.clone(),
                bucket.clone(),
                "auto".to_owned(),
                access_key_id.clone(),
                secret_access_key.clone(),
            ))),
            Self::Firebase {
                service_account,
                bucket,
                storage_base_url,
            } => Ok(Arc::new(firebase::FirebaseStorage::new(
                http_client()?,
                bucket.clone(),
                storage_base_url
                    .clone()
                    .unwrap_or_else(|| "https://storage.googleapis.com".to_owned()),
                service_account.clone(),
            )?)),
            Self::VercelBlob {
                token,
                store_id,
                access,
                store_url,
                api_url,
            } => Ok(Arc::new(blob::BlobStorage::new(
                http_client()?,
                token.clone(),
                store_id.clone(),
                *access,
                store_url.clone(),
                api_url.clone(),
            )?)),
        }
    }
}

/// Build the process-wide HTTP client used by all remote storage backends.
///
/// `rustls-tls` from reqwest 0.12 uses ring plus bundled webpki roots, so the
/// resulting binary works in a scratch image without `/etc/ssl` files.
pub fn http_client() -> StorageResult<Client> {
    Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(120))
        .user_agent(concat!("fastbin/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(StorageError::from)
}

/// Percent-encode every byte except RFC 3986 unreserved characters.
pub fn percent_encode_all(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_object_names_fully() {
        assert_eq!(percent_encode_all("abc123"), "abc123");
        assert_eq!(percent_encode_all("a/b c"), "a%2Fb%20c");
        assert_eq!(percent_encode_all("a+b?c#d"), "a%2Bb%3Fc%23d");
    }

    #[test]
    fn parses_blob_access() {
        assert_eq!(BlobAccess::parse("public").unwrap(), BlobAccess::Public);
        assert_eq!(BlobAccess::parse("PRIVATE").unwrap(), BlobAccess::Private);
        assert_eq!(BlobAccess::parse("").unwrap(), BlobAccess::Public);
        assert!(BlobAccess::parse("secret").is_err());
    }
}
