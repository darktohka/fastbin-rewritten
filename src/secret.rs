//! HMAC-SHA256 delete tokens.
//!
//! A delete token has the form `{key}.{signature}` where the signature is
//! `base64url-no-pad(HMAC-SHA256(SERVER_SECRET, "fastbin:delete:" + key))`.
//! Verification recomputes the HMAC and compares it in constant time.

use aws_lc_rs::hmac;
use base64::prelude::{BASE64_URL_SAFE_NO_PAD, Engine as _};

/// Domain-separation prefix so tokens cannot be confused with other HMAC uses.
pub const DELETE_TOKEN_CONTEXT: &str = "fastbin:delete:";

/// Create the delete token for `key`.
pub fn sign(server_secret: &str, key: &str) -> String {
    let signature = signature(server_secret, key);
    format!("{key}.{}", BASE64_URL_SAFE_NO_PAD.encode(signature))
}

/// Verify a delete token and return the key it authorizes.
///
/// Returns `None` for a malformed token, a bad signature, or a signature
/// produced with a different secret. The comparison is constant time.
pub fn verify(server_secret: &str, token: &str) -> Option<String> {
    let (key, encoded_signature) = token.split_once('.')?;
    if key.is_empty() {
        return None;
    }

    let signature = BASE64_URL_SAFE_NO_PAD.decode(encoded_signature).ok()?;
    let hmac_key = hmac::Key::new(hmac::HMAC_SHA256, server_secret.as_bytes());

    let mut message = Vec::with_capacity(DELETE_TOKEN_CONTEXT.len() + key.len());
    message.extend_from_slice(DELETE_TOKEN_CONTEXT.as_bytes());
    message.extend_from_slice(key.as_bytes());

    hmac::verify(&hmac_key, &message, &signature).ok()?;
    Some(key.to_owned())
}

fn signature(server_secret: &str, key: &str) -> Vec<u8> {
    let hmac_key = hmac::Key::new(hmac::HMAC_SHA256, server_secret.as_bytes());

    let mut message = Vec::with_capacity(DELETE_TOKEN_CONTEXT.len() + key.len());
    message.extend_from_slice(DELETE_TOKEN_CONTEXT.as_bytes());
    message.extend_from_slice(key.as_bytes());

    hmac::sign(&hmac_key, &message).as_ref().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_and_verifies() {
        let token = sign("super-secret", "abc12345");
        assert!(token.starts_with("abc12345."));
        assert_eq!(verify("super-secret", &token), Some("abc12345".to_owned()));
    }

    #[test]
    fn rejects_tampered_signature() {
        let token = sign("super-secret", "abc12345");
        let (key, signature) = token.split_once('.').unwrap();
        let mut signature = signature.to_owned();
        let last = signature.pop().unwrap();
        signature.push(if last == 'A' { 'B' } else { 'A' });
        assert_eq!(verify("super-secret", &format!("{key}.{signature}")), None);
    }

    #[test]
    fn rejects_tampered_key() {
        let token = sign("super-secret", "abc12345");
        let (_, signature) = token.split_once('.').unwrap();
        assert_eq!(
            verify("super-secret", &format!("zzz12345.{signature}")),
            None
        );
    }

    #[test]
    fn rejects_wrong_secret() {
        let token = sign("super-secret", "abc12345");
        assert_eq!(verify("other-secret", &token), None);
    }

    #[test]
    fn rejects_malformed_tokens() {
        assert_eq!(verify("super-secret", ""), None);
        assert_eq!(verify("super-secret", "abc"), None);
        assert_eq!(verify("super-secret", ".abc"), None);
        assert_eq!(verify("super-secret", "abc."), None);
        assert_eq!(verify("super-secret", "abc.!!!!"), None);
    }
}
