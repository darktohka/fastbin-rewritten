//! Configuration loading.
//!
//! All configuration comes from the process environment. We deliberately do
//! not load `.env` files: Docker `--env-file`, systemd `EnvironmentFile=`, or
//! the host shell are expected to provide the variables. `Config` has public
//! fields so tests can build one directly with `..Config::default()`.

use std::env;
use std::path::PathBuf;

use crate::storage::StorageConfig;
use crate::storage::firebase::ServiceAccount;

/// Default maximum snippet length in characters.
pub const DEFAULT_MAX_BODY_LENGTH: usize = 500_000;
/// Default maximum request payload size in bytes (10 MiB).
pub const DEFAULT_MAX_PAYLOAD_SIZE: usize = 10 * 1024 * 1024;

/// Expiry choices accepted by `POST /api/documents` and advertised by
/// `GET /api/config`.
pub const EXPIRY_OPTIONS: &[(&str, Option<i64>)] = &[
    ("no expiry", None),
    ("1 hour", Some(3_600)),
    ("6 hours", Some(21_600)),
    ("12 hours", Some(43_200)),
    ("1 day", Some(86_400)),
    ("3 days", Some(259_200)),
    ("1 week", Some(604_800)),
    ("1 month", Some(2_592_000)),
];

/// Returns `true` when `expires_in` is one of [`EXPIRY_OPTIONS`].
///
/// `None` means "no expiry" and is always allowed.
pub fn is_allowed_expiry(expires_in: Option<i64>) -> bool {
    EXPIRY_OPTIONS
        .iter()
        .any(|(_, seconds)| *seconds == expires_in)
}

/// Parse a payload size such as `10mb`, `512kb`, `1gb`, or `1048576`.
///
/// Suffixes are case-insensitive and use binary (1024) multiples. Plain values
/// without a suffix are bytes. A lone `b` suffix is accepted as bytes.
pub fn parse_payload_size(raw: &str) -> Result<usize, String> {
    let value = raw.trim().to_ascii_lowercase();

    if value.is_empty() {
        return Err("payload size must not be empty".to_owned());
    }

    let (number, multiplier) = if let Some(number) = value.strip_suffix("kb") {
        (number, 1024_u64)
    } else if let Some(number) = value.strip_suffix("mb") {
        (number, 1024_u64 * 1024)
    } else if let Some(number) = value.strip_suffix("gb") {
        (number, 1024_u64 * 1024 * 1024)
    } else if let Some(number) = value.strip_suffix('b') {
        (number, 1_u64)
    } else {
        (value.as_str(), 1_u64)
    };

    let number = number.trim();
    if number.is_empty() {
        return Err(format!("invalid payload size {raw:?}"));
    }

    let amount: u64 = number
        .parse()
        .map_err(|_| format!("invalid payload size {raw:?}"))?;
    let bytes = amount
        .checked_mul(multiplier)
        .ok_or_else(|| format!("payload size {raw:?} is too large"))?;

    usize::try_from(bytes).map_err(|_| format!("payload size {raw:?} is too large"))
}

/// Parse a boolean environment value.
pub fn parse_bool(name: &str, raw: &str) -> Result<bool, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => Err(format!("{name} must be a boolean, got {raw:?}")),
    }
}

/// Normalize a Firebase Storage bucket name.
///
/// Names that already contain a dot (including `.appspot.com`) are kept as-is;
/// bare names such as `my-project` become `my-project.appspot.com`.
pub fn normalize_firebase_bucket(raw: &str) -> String {
    let bucket = raw.trim();
    if bucket.ends_with(".appspot.com") || bucket.contains('.') {
        bucket.to_owned()
    } else {
        format!("{bucket}.appspot.com")
    }
}

/// Runtime configuration.
#[derive(Debug, Clone)]
pub struct Config {
    pub port: u16,
    pub bind_addr: String,
    pub dist_dir: PathBuf,
    pub log_dir: PathBuf,
    pub storage: StorageConfig,
    pub limits_max_body_length: usize,
    pub limits_max_payload_size: usize,
    pub server_secret: String,
    pub captcha_enabled: bool,
    pub captcha_count: u32,
    pub captcha_size: u32,
    pub captcha_difficulty: u32,
    pub captcha_token_ttl_seconds: u64,
    pub abuse_report_email: Option<String>,
    pub about_file: PathBuf,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            port: 3000,
            bind_addr: "0.0.0.0".to_owned(),
            dist_dir: PathBuf::from("./dist"),
            log_dir: PathBuf::from("./logs"),
            storage: StorageConfig::File {
                location: PathBuf::from("./storage"),
            },
            limits_max_body_length: DEFAULT_MAX_BODY_LENGTH,
            limits_max_payload_size: DEFAULT_MAX_PAYLOAD_SIZE,
            server_secret: "test-secret".to_owned(),
            captcha_enabled: true,
            captcha_count: 50,
            captcha_size: 32,
            captcha_difficulty: 4,
            captcha_token_ttl_seconds: 1200,
            abuse_report_email: None,
            about_file: PathBuf::from("./README.md"),
        }
    }
}

impl Config {
    /// Read and validate the configuration from the process environment.
    ///
    /// Errors name the offending variable and are printed to stderr by `main`
    /// before exiting with status 1.
    pub fn from_env() -> Result<Self, String> {
        let port = parse_env("PORT", 3000_u16)?;
        let bind_addr = env_string("BIND_ADDR").unwrap_or_else(|| "0.0.0.0".to_owned());
        let dist_dir = PathBuf::from(env_string("DIST_DIR").unwrap_or_else(|| "./dist".to_owned()));
        let log_dir = PathBuf::from(env_string("LOG_DIR").unwrap_or_else(|| "./logs".to_owned()));

        let limits_max_body_length = parse_env("LIMITS_MAX_BODY_LENGTH", DEFAULT_MAX_BODY_LENGTH)?;
        let limits_max_payload_size = match env_string("LIMITS_MAX_PAYLOAD_SIZE") {
            Some(raw) => parse_payload_size(&raw)?,
            None => DEFAULT_MAX_PAYLOAD_SIZE,
        };

        let server_secret = env::var("SERVER_SECRET")
            .map_err(|_| "SERVER_SECRET must be set to a non-empty value".to_owned())?
            .trim()
            .to_owned();
        if server_secret.is_empty() {
            return Err("SERVER_SECRET must be set to a non-empty value".to_owned());
        }

        let captcha_enabled = match env_string("CAPTCHA_ENABLED") {
            Some(raw) => parse_bool("CAPTCHA_ENABLED", &raw)?,
            None => true,
        };

        let storage = StorageConfig::from_env()?;

        Ok(Self {
            port,
            bind_addr,
            dist_dir,
            log_dir,
            storage,
            limits_max_body_length,
            limits_max_payload_size,
            server_secret,
            captcha_enabled,
            captcha_count: parse_env("CAPTCHA_COUNT", 50_u32)?,
            captcha_size: parse_env("CAPTCHA_SIZE", 32_u32)?,
            captcha_difficulty: parse_env("CAPTCHA_DIFFICULTY", 4_u32)?,
            captcha_token_ttl_seconds: parse_env("CAPTCHA_TOKEN_TTL_SECONDS", 1200_u64)?,
            abuse_report_email: env_string("ABUSE_REPORT_EMAIL").filter(|value| !value.is_empty()),
            about_file: PathBuf::from(
                env_string("ABOUT_FILE").unwrap_or_else(|| "./README.md".to_owned()),
            ),
        })
    }
}

fn env_string(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn parse_env<T>(name: &str, default: T) -> Result<T, String>
where
    T: std::str::FromStr,
{
    match env_string(name) {
        Some(raw) => raw
            .parse()
            .map_err(|_| format!("{name} has an invalid value: {raw:?}")),
        None => Ok(default),
    }
}

/// Parse a required, non-empty environment variable.
pub fn require_env(name: &str) -> Result<String, String> {
    match env::var(name) {
        Ok(value) if !value.trim().is_empty() => Ok(value.trim().to_owned()),
        _ => Err(format!("{name} must be set")),
    }
}

/// Parse an optional environment variable, treating empty values as unset.
pub fn optional_env(name: &str) -> Option<String> {
    env_string(name)
}

/// Read `FIREBASE_SERVICE_ACCOUNT`, parse it and name the variable on failure.
pub fn service_account_from_env() -> Result<ServiceAccount, String> {
    let raw = env::var("FIREBASE_SERVICE_ACCOUNT")
        .map_err(|_| "FIREBASE_SERVICE_ACCOUNT must be set".to_owned())?;
    if raw.trim().is_empty() {
        return Err("FIREBASE_SERVICE_ACCOUNT must be set".to_owned());
    }
    ServiceAccount::parse(&raw)
        .map_err(|error| format!("FIREBASE_SERVICE_ACCOUNT is invalid: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_payload_sizes() {
        assert_eq!(parse_payload_size("10mb").unwrap(), 10 * 1024 * 1024);
        assert_eq!(parse_payload_size("512kb").unwrap(), 512 * 1024);
        assert_eq!(parse_payload_size("1GB").unwrap(), 1024 * 1024 * 1024);
        assert_eq!(parse_payload_size("2048").unwrap(), 2048);
        assert_eq!(parse_payload_size("2048b").unwrap(), 2048);
        assert_eq!(parse_payload_size(" 3 Mb ").unwrap(), 3 * 1024 * 1024);
    }

    #[test]
    fn rejects_bad_payload_sizes() {
        assert!(parse_payload_size("").is_err());
        assert!(parse_payload_size("nope").is_err());
        assert!(parse_payload_size("10tb").is_err());
        assert!(parse_payload_size("kb").is_err());
        assert!(parse_payload_size("999999999999999999999gb").is_err());
    }

    #[test]
    fn expiry_allow_list() {
        assert!(is_allowed_expiry(None));
        assert!(is_allowed_expiry(Some(3600)));
        assert!(is_allowed_expiry(Some(2_592_000)));
        assert!(!is_allowed_expiry(Some(0)));
        assert!(!is_allowed_expiry(Some(60)));
        assert!(!is_allowed_expiry(Some(-3600)));
        assert_eq!(EXPIRY_OPTIONS.len(), 8);
        assert_eq!(EXPIRY_OPTIONS[0], ("no expiry", None));
    }

    #[test]
    fn normalizes_firebase_buckets() {
        assert_eq!(
            normalize_firebase_bucket("my-project"),
            "my-project.appspot.com"
        );
        assert_eq!(
            normalize_firebase_bucket("my-project.appspot.com"),
            "my-project.appspot.com"
        );
        assert_eq!(
            normalize_firebase_bucket("custom.example.com"),
            "custom.example.com"
        );
        assert_eq!(
            normalize_firebase_bucket("  spaced  "),
            "spaced.appspot.com"
        );
    }

    #[test]
    fn parses_booleans() {
        assert!(parse_bool("X", "true").unwrap());
        assert!(parse_bool("X", " YES ").unwrap());
        assert!(!parse_bool("X", "off").unwrap());
        assert!(parse_bool("X", "maybe").is_err());
    }
}
