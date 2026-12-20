//! The JSON envelope stored in the storage backend.
//!
//! Plain snippets keep their text in `contents`. Encrypted snippets keep the
//! base64 ciphertext in `ciphertext` and omit `contents`; the API maps the
//! ciphertext back into `contents` on reads so the frontend only deals with a
//! single field.

use serde::{Deserialize, Serialize};

/// Current envelope version.
pub const ENVELOPE_VERSION: u32 = 1;

/// Client-side encryption metadata. The server never decrypts anything.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CryptoParams {
    pub alg: String,
    pub kdf: String,
    pub salt: String,
    pub iv: String,
    pub iterations: u64,
}

/// On-disk JSON envelope. Timestamps are Unix epoch milliseconds.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Envelope {
    pub v: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contents: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ciphertext: Option<String>,
    pub encrypted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crypto: Option<CryptoParams>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub expires_at: Option<i64>,
}

/// A snippet after decoding storage bytes, either as an envelope or as a
/// legacy plaintext object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSnippet {
    /// Plaintext, or the base64 ciphertext when [`Self::encrypted`] is true.
    pub contents: String,
    pub encrypted: bool,
    pub crypto: Option<CryptoParams>,
    pub author: Option<String>,
    pub created_at: i64,
    pub expires_at: Option<i64>,
}

impl Envelope {
    /// Plaintext envelope.
    pub fn plaintext(
        contents: String,
        author: Option<String>,
        created_at: i64,
        expires_at: Option<i64>,
    ) -> Self {
        Self {
            v: ENVELOPE_VERSION,
            contents: Some(contents),
            ciphertext: None,
            encrypted: false,
            crypto: None,
            author,
            created_at,
            expires_at,
        }
    }

    /// Encrypted envelope; `ciphertext` is the base64 payload received from
    /// the client.
    pub fn encrypted(
        ciphertext: String,
        crypto: CryptoParams,
        author: Option<String>,
        created_at: i64,
        expires_at: Option<i64>,
    ) -> Self {
        Self {
            v: ENVELOPE_VERSION,
            contents: None,
            ciphertext: Some(ciphertext),
            encrypted: true,
            crypto: Some(crypto),
            author,
            created_at,
            expires_at,
        }
    }

    /// Serialize for storage.
    pub fn to_bytes(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(self)
    }

    /// Try to decode a stored object as an envelope.
    ///
    /// Anything that does not look like an envelope (wrong JSON shape,
    /// missing version/encrypted flag, inconsistent payload) is reported as
    /// `None` so callers can fall back to treating the bytes as legacy
    /// plaintext.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let envelope: Envelope = serde_json::from_slice(bytes).ok()?;

        if envelope.v != ENVELOPE_VERSION || envelope.encrypted != envelope.ciphertext.is_some() {
            return None;
        }

        if envelope.encrypted {
            if envelope.crypto.is_none() || envelope.contents.is_some() {
                return None;
            }
        } else if envelope.contents.is_none() {
            return None;
        }

        Some(envelope)
    }

    /// Convert into the API-facing representation.
    pub fn into_snippet(self) -> StoredSnippet {
        let contents = if self.encrypted {
            self.ciphertext.unwrap_or_default()
        } else {
            self.contents.unwrap_or_default()
        };

        StoredSnippet {
            contents,
            encrypted: self.encrypted,
            crypto: self.crypto,
            author: self.author,
            created_at: self.created_at,
            expires_at: self.expires_at,
        }
    }
}

impl StoredSnippet {
    /// Decode storage bytes, falling back to a legacy plaintext object when
    /// they are not a valid envelope.
    pub fn from_storage_bytes(bytes: &[u8]) -> Self {
        match Envelope::from_bytes(bytes) {
            Some(envelope) => envelope.into_snippet(),
            None => Self {
                contents: String::from_utf8_lossy(bytes).into_owned(),
                encrypted: false,
                crypto: None,
                author: None,
                created_at: 0,
                expires_at: None,
            },
        }
    }

    /// True when `now_ms` is at or past the stored expiry.
    pub fn is_expired(&self, now_ms: i64) -> bool {
        self.expires_at
            .is_some_and(|expires_at| expires_at <= now_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crypto() -> CryptoParams {
        CryptoParams {
            alg: "AES-256-GCM".to_owned(),
            kdf: "PBKDF2-SHA256".to_owned(),
            salt: "c2FsdHNhbHRzYWx0c2FsdA==".to_owned(),
            iv: "aXZpdml2aXZpdml2".to_owned(),
            iterations: 210_000,
        }
    }

    #[test]
    fn plaintext_envelope_roundtrip() {
        let envelope = Envelope::plaintext(
            "hello world".to_owned(),
            Some("alice".to_owned()),
            1_690_000_000_000,
            Some(1_690_003_600_000),
        );
        let bytes = envelope.to_bytes().unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();

        assert_eq!(json["v"], 1);
        assert_eq!(json["contents"], "hello world");
        assert_eq!(json["encrypted"], false);
        assert_eq!(json["author"], "alice");
        assert_eq!(json["createdAt"], 1_690_000_000_000_i64);
        assert_eq!(json["expiresAt"], 1_690_003_600_000_i64);
        assert!(json.get("ciphertext").is_none());
        assert!(json.get("crypto").is_none());

        let decoded = Envelope::from_bytes(&bytes).unwrap().into_snippet();
        assert_eq!(decoded.contents, "hello world");
        assert!(!decoded.encrypted);
        assert_eq!(decoded.author.as_deref(), Some("alice"));
    }

    #[test]
    fn encrypted_envelope_roundtrip() {
        let envelope = Envelope::encrypted(
            "ZmFrZS1jaXBoZXJ0ZXh0".to_owned(),
            crypto(),
            None,
            1_690_000_000_000,
            None,
        );
        let bytes = envelope.to_bytes().unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();

        assert!(json.get("contents").is_none());
        assert_eq!(json["ciphertext"], "ZmFrZS1jaXBoZXJ0ZXh0");
        assert_eq!(json["encrypted"], true);
        assert_eq!(json["crypto"]["alg"], "AES-256-GCM");
        assert_eq!(json["expiresAt"], serde_json::Value::Null);

        let decoded = Envelope::from_bytes(&bytes).unwrap().into_snippet();
        assert!(decoded.encrypted);
        assert_eq!(decoded.contents, "ZmFrZS1jaXBoZXJ0ZXh0");
        assert_eq!(decoded.crypto, Some(crypto()));
    }

    #[test]
    fn timestamps_default_for_foreign_objects() {
        let envelope =
            Envelope::from_bytes(br#"{"v":1,"contents":"old","encrypted":false}"#).unwrap();
        let snippet = envelope.into_snippet();
        assert_eq!(snippet.created_at, 0);
        assert_eq!(snippet.expires_at, None);
        assert_eq!(snippet.author, None);
    }

    #[test]
    fn legacy_plaintext_fallback() {
        let snippet = StoredSnippet::from_storage_bytes(b"just some text\nnot json");
        assert_eq!(snippet.contents, "just some text\nnot json");
        assert!(!snippet.encrypted);
        assert_eq!(snippet.crypto, None);
        assert_eq!(snippet.created_at, 0);
        assert_eq!(snippet.expires_at, None);

        // Valid JSON that is not an envelope is also legacy plaintext.
        let snippet = StoredSnippet::from_storage_bytes(br#"{"hello":"world"}"#);
        assert_eq!(snippet.contents, r#"{"hello":"world"}"#);
        assert!(!snippet.encrypted);
    }

    #[test]
    fn rejects_inconsistent_envelopes() {
        assert!(Envelope::from_bytes(br#"{"v":2,"contents":"x","encrypted":false}"#).is_none());
        assert!(Envelope::from_bytes(br#"{"v":1,"encrypted":false}"#).is_none());
        assert!(Envelope::from_bytes(br#"{"v":1,"encrypted":true,"contents":"x"}"#).is_none());
        assert!(Envelope::from_bytes(br#"{"v":1,"encrypted":true,"ciphertext":"x"}"#).is_none());
        assert!(
            Envelope::from_bytes(br#"{"v":1,"encrypted":false,"contents":"x","ciphertext":"y"}"#)
                .is_none()
        );
    }

    #[test]
    fn detects_expiry() {
        let mut snippet = StoredSnippet::from_storage_bytes(b"x");
        assert!(!snippet.is_expired(i64::MAX));
        snippet.expires_at = Some(1000);
        assert!(!snippet.is_expired(999));
        assert!(snippet.is_expired(1000));
        assert!(snippet.is_expired(1001));
    }
}
