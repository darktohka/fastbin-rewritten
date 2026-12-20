//! Firebase Storage backend using the Google Cloud Storage JSON API.
//!
//! No Firebase/Google SDK is used. A service-account JWT (RS256, signed with
//! `aws-lc-rs`) is exchanged for an OAuth access token, which is cached in
//! memory and refreshed 60 seconds before it expires. Objects are stored
//! through the media upload/object API.

use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{KeyPair, RSA_PKCS1_SHA256, RsaKeyPair};
use base64::prelude::{BASE64_STANDARD, BASE64_URL_SAFE_NO_PAD, Engine as _};
use bytes::Bytes;
use reqwest::{Client, Method, Response, StatusCode};
use serde::Deserialize;
use tokio::sync::Mutex;
use url::Url;

use super::{Storage, StorageResult, percent_encode_all};
use crate::error::StorageError;

const STORAGE_SCOPE: &str = "https://www.googleapis.com/auth/devstorage.read_write";
const TOKEN_REFRESH_MARGIN_SECONDS: u64 = 60;

/// The fields fastbin needs from a Firebase service-account JSON document.
#[derive(Debug, Clone, Deserialize)]
pub struct ServiceAccount {
    pub client_email: String,
    pub private_key: String,
    pub token_uri: String,
}

#[derive(Deserialize)]
struct RawServiceAccount {
    client_email: Option<String>,
    private_key: Option<String>,
    token_uri: Option<String>,
}

impl ServiceAccount {
    /// Parse and validate the JSON stored in `FIREBASE_SERVICE_ACCOUNT`.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let parsed: RawServiceAccount =
            serde_json::from_str(raw).map_err(|error| format!("invalid JSON: {error}"))?;

        let client_email = parsed
            .client_email
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| "client_email is missing".to_owned())?;
        let private_key = parsed
            .private_key
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| "private_key is missing".to_owned())?;
        let token_uri = parsed
            .token_uri
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| "token_uri is missing".to_owned())?;

        Url::parse(&token_uri).map_err(|error| format!("token_uri is invalid: {error}"))?;

        Ok(Self {
            client_email,
            private_key,
            token_uri,
        })
    }
}

/// Decode the PKCS#8 DER bytes from a PEM private key.
fn pkcs8_der_from_pem(pem: &str) -> Result<Vec<u8>, String> {
    let base64: String = pem
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("-----"))
        .flat_map(|line| line.split_whitespace())
        .collect();

    if base64.is_empty() {
        return Err("private_key does not contain PEM data".to_owned());
    }

    BASE64_STANDARD
        .decode(base64)
        .map_err(|error| format!("private_key is not valid base64: {error}"))
}

struct CachedToken {
    access_token: String,
    expires_at: u64,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    expires_in: Option<u64>,
}

pub struct FirebaseStorage {
    client: Client,
    bucket: String,
    base_url: String,
    service_account: ServiceAccount,
    key_pair: RsaKeyPair,
    token: Mutex<Option<CachedToken>>,
}

impl FirebaseStorage {
    pub fn new(
        client: Client,
        bucket: String,
        base_url: String,
        service_account: ServiceAccount,
    ) -> StorageResult<Self> {
        let der = pkcs8_der_from_pem(&service_account.private_key).map_err(StorageError::Config)?;
        let key_pair = RsaKeyPair::from_pkcs8(&der).map_err(|error| {
            StorageError::Config(format!("private_key is not a PKCS#8 RSA key: {error}"))
        })?;

        Ok(Self {
            client,
            bucket,
            base_url: base_url.trim_end_matches('/').to_owned(),
            service_account,
            key_pair,
            token: Mutex::new(None),
        })
    }

    fn upload_url(&self, key: &str) -> String {
        format!(
            "{}/upload/storage/v1/b/{}/o?uploadType=media&name={}",
            self.base_url,
            percent_encode_all(&self.bucket),
            percent_encode_all(key),
        )
    }

    fn object_url(&self, key: &str, query: &str) -> String {
        format!(
            "{}/storage/v1/b/{}/o/{}{}",
            self.base_url,
            percent_encode_all(&self.bucket),
            percent_encode_all(key),
            query,
        )
    }

    fn build_jwt(&self, now: u64) -> StorageResult<String> {
        let header = BASE64_URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
        let claims = serde_json::json!({
            "iss": self.service_account.client_email,
            "scope": STORAGE_SCOPE,
            "aud": self.service_account.token_uri,
            "iat": now,
            "exp": now + 3600,
        });
        let claims = serde_json::to_vec(&claims)
            .map_err(|error| StorageError::Other(format!("failed to build JWT claims: {error}")))?;
        let claims = BASE64_URL_SAFE_NO_PAD.encode(claims);
        let signing_input = format!("{header}.{claims}");

        let mut signature = vec![0_u8; self.key_pair.public_key().modulus_len()];
        self.key_pair
            .sign(
                &RSA_PKCS1_SHA256,
                &SystemRandom::new(),
                signing_input.as_bytes(),
                &mut signature,
            )
            .map_err(|error| {
                StorageError::Other(format!("failed to sign service-account JWT: {error}"))
            })?;

        Ok(format!(
            "{signing_input}.{}",
            BASE64_URL_SAFE_NO_PAD.encode(signature)
        ))
    }

    async fn access_token(&self) -> StorageResult<String> {
        let now = unix_seconds();

        {
            let cached = self.token.lock().await;
            if let Some(token) = cached.as_ref()
                && token.expires_at > now + TOKEN_REFRESH_MARGIN_SECONDS
            {
                return Ok(token.access_token.clone());
            }
        }

        let jwt = self.build_jwt(now)?;
        let response = self
            .client
            .post(&self.service_account.token_uri)
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                ("assertion", jwt.as_str()),
            ])
            .send()
            .await?;

        if !response.status().is_success() {
            return Err(status_error(response).await);
        }

        let token: TokenResponse = response
            .json()
            .await
            .map_err(|error| StorageError::Invalid(format!("invalid token response: {error}")))?;
        let expires_at = now.saturating_add(token.expires_in.unwrap_or(3600));

        let mut cached = self.token.lock().await;
        *cached = Some(CachedToken {
            access_token: token.access_token.clone(),
            expires_at,
        });

        Ok(token.access_token)
    }

    async fn send(
        &self,
        method: Method,
        url: String,
        body: Option<Bytes>,
    ) -> StorageResult<Response> {
        let token = self.access_token().await?;
        let mut request = self.client.request(method, url).bearer_auth(token);

        if let Some(body) = body {
            request = request
                .header(reqwest::header::CONTENT_TYPE, "text/plain")
                .body(body);
        }

        request.send().await.map_err(StorageError::from)
    }
}

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

async fn status_error(response: Response) -> StorageError {
    let status = response.status().as_u16();
    let body = response.text().await.unwrap_or_default();
    StorageError::Status {
        status,
        body: body.chars().take(512).collect(),
    }
}

fn missing(status: StatusCode) -> bool {
    status == StatusCode::NOT_FOUND
}

#[async_trait]
impl Storage for FirebaseStorage {
    async fn create(&self, key: &str, data: Bytes) -> StorageResult<()> {
        let response = self
            .send(Method::POST, self.upload_url(key), Some(data))
            .await?;

        if response.status().is_success() {
            Ok(())
        } else {
            Err(status_error(response).await)
        }
    }

    async fn get(&self, key: &str) -> StorageResult<Option<Bytes>> {
        let response = self
            .send(Method::GET, self.object_url(key, "?alt=media"), None)
            .await?;

        if response.status().is_success() {
            Ok(Some(response.bytes().await?))
        } else if missing(response.status()) {
            Ok(None)
        } else {
            Err(status_error(response).await)
        }
    }

    async fn exists(&self, key: &str) -> StorageResult<bool> {
        let response = self
            .send(Method::GET, self.object_url(key, "?fields=name"), None)
            .await?;

        if response.status().is_success() {
            Ok(true)
        } else if missing(response.status()) {
            Ok(false)
        } else {
            Err(status_error(response).await)
        }
    }

    async fn delete(&self, key: &str) -> StorageResult<bool> {
        let response = self
            .send(Method::DELETE, self.object_url(key, ""), None)
            .await?;

        if response.status().is_success() || missing(response.status()) {
            Ok(true)
        } else {
            Err(status_error(response).await)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::signature::{RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey};

    const TEST_PEM: &str = include_str!("../../tests/fixtures/test_service_account.pem");

    fn service_account_json() -> String {
        serde_json::json!({
            "type": "service_account",
            "project_id": "fastbin-test",
            "private_key_id": "key-id",
            "private_key": TEST_PEM,
            "client_email": "fastbin@fastbin-test.iam.gserviceaccount.com",
            "client_id": "123",
            "token_uri": "https://oauth2.googleapis.com/token",
        })
        .to_string()
    }

    fn test_storage() -> FirebaseStorage {
        FirebaseStorage::new(
            reqwest::Client::new(),
            "testbucket".to_owned(),
            "https://storage.googleapis.com".to_owned(),
            ServiceAccount::parse(&service_account_json()).unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn parses_service_account() {
        let account = ServiceAccount::parse(&service_account_json()).unwrap();
        assert_eq!(
            account.client_email,
            "fastbin@fastbin-test.iam.gserviceaccount.com"
        );
        assert_eq!(account.token_uri, "https://oauth2.googleapis.com/token");
        assert!(account.private_key.contains("BEGIN PRIVATE KEY"));
    }

    #[test]
    fn rejects_incomplete_service_accounts() {
        assert!(ServiceAccount::parse("not json").is_err());
        assert!(ServiceAccount::parse(r#"{"client_email":"a@b.c"}"#).is_err());
        assert!(
            ServiceAccount::parse(
                r#"{"client_email":"a@b.c","private_key":"x","token_uri":"not a url"}"#
            )
            .is_err()
        );
    }

    #[test]
    fn decodes_pkcs8_pem() {
        let der = pkcs8_der_from_pem(TEST_PEM).unwrap();
        assert!(der.starts_with(&[0x30]));
        assert!(RsaKeyPair::from_pkcs8(&der).is_ok());
    }

    #[test]
    fn signs_rs256_service_account_jwt() {
        let storage = test_storage();
        let now = 1_700_000_000;
        let jwt = storage.build_jwt(now).unwrap();
        let segments = jwt.split('.').collect::<Vec<_>>();
        assert_eq!(segments.len(), 3);

        let header: serde_json::Value =
            serde_json::from_slice(&BASE64_URL_SAFE_NO_PAD.decode(segments[0]).unwrap()).unwrap();
        assert_eq!(header["alg"], "RS256");
        assert_eq!(header["typ"], "JWT");

        let claims: serde_json::Value =
            serde_json::from_slice(&BASE64_URL_SAFE_NO_PAD.decode(segments[1]).unwrap()).unwrap();
        assert_eq!(
            claims["iss"],
            "fastbin@fastbin-test.iam.gserviceaccount.com"
        );
        assert_eq!(claims["aud"], "https://oauth2.googleapis.com/token");
        assert_eq!(claims["scope"], STORAGE_SCOPE);
        assert_eq!(claims["iat"], now);
        assert_eq!(claims["exp"], now + 3600);

        let signature = BASE64_URL_SAFE_NO_PAD.decode(segments[2]).unwrap();
        assert_eq!(signature.len(), 256, "RSA-2048 signature length");

        let public_key = UnparsedPublicKey::new(
            &RSA_PKCS1_2048_8192_SHA256,
            storage.key_pair.public_key().as_ref(),
        );
        let signing_input = format!("{}.{}", segments[0], segments[1]);
        public_key
            .verify(signing_input.as_bytes(), &signature)
            .expect("the JWT signature must verify with the service-account public key");
    }
}
