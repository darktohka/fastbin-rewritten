//! Snippet key generation and validation.

/// Number of characters in a generated key.
pub const KEY_LENGTH: usize = 8;
/// Maximum accepted key length.
pub const MAX_KEY_LENGTH: usize = 64;

const ALPHABET: &[u8; 36] = b"abcdefghijklmnopqrstuvwxyz0123456789";
/// Largest multiple of 36 that fits in a byte; bytes at or above this are
/// rejected to avoid modulo bias.
const UNBIASED_LIMIT: u8 = 252;

/// Generate an 8-character lowercase alphanumeric key.
pub fn generate_key() -> Result<String, getrandom::Error> {
    let mut key = String::with_capacity(KEY_LENGTH);
    let mut bytes = [0_u8; 32];

    while key.len() < KEY_LENGTH {
        getrandom::fill(&mut bytes)?;
        for byte in bytes {
            if byte >= UNBIASED_LIMIT {
                continue;
            }
            key.push(ALPHABET[(byte % 36) as usize] as char);
            if key.len() == KEY_LENGTH {
                break;
            }
        }
    }

    Ok(key)
}

/// Returns `true` for `[a-z0-9]{1,64}` keys.
///
/// Every document route validates this before touching storage, which also
/// rules out path traversal such as `../secret`.
pub fn is_valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_KEY_LENGTH
        && key
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_well_formed_keys() {
        for _ in 0..64 {
            let key = generate_key().unwrap();
            assert_eq!(key.len(), KEY_LENGTH);
            assert!(is_valid_key(&key), "unexpected characters in {key:?}");
        }
    }

    #[test]
    fn keys_are_not_constant() {
        let keys: std::collections::HashSet<_> = (0..32).map(|_| generate_key().unwrap()).collect();
        assert!(keys.len() > 1, "key generation looks deterministic");
    }

    #[test]
    fn validates_keys() {
        assert!(is_valid_key("abc123"));
        assert!(is_valid_key("0"));
        assert!(is_valid_key(&"a".repeat(64)));
        assert!(!is_valid_key(""));
        assert!(!is_valid_key(&"a".repeat(65)));
        assert!(!is_valid_key("ABC123"));
        assert!(!is_valid_key("abc-123"));
        assert!(!is_valid_key("abc/123"));
        assert!(!is_valid_key("../etc/passwd"));
        assert!(!is_valid_key("abc.def"));
    }
}
