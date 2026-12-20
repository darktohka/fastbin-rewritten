//! Shared application state.

use std::sync::Arc;

use pow_captcha_axum::CaptchaState;

use crate::config::Config;
use crate::storage::Storage;

/// Everything a request handler needs.
///
/// Tests construct this directly, without touching environment variables.
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub storage: Arc<dyn Storage>,
    pub captcha: Option<CaptchaState>,
    pub about: Arc<str>,
}

impl AppState {
    pub fn new(
        config: Arc<Config>,
        storage: Arc<dyn Storage>,
        captcha: Option<CaptchaState>,
        about: Arc<str>,
    ) -> Self {
        Self {
            config,
            storage,
            captcha,
            about,
        }
    }

    /// Build the captcha state from configuration when captcha is enabled.
    pub fn captcha_from_config(config: &Config) -> Option<CaptchaState> {
        if !config.captcha_enabled {
            return None;
        }

        use pow_captcha_axum::{CaptchaConfig, ChallengeParams};
        use std::time::Duration;

        Some(CaptchaState::in_memory(CaptchaConfig {
            challenge: ChallengeParams {
                count: config.captcha_count,
                size: config.captcha_size,
                difficulty: config.captcha_difficulty,
                ttl: Duration::from_secs(600),
            },
            token_ttl: Duration::from_secs(config.captcha_token_ttl_seconds),
            // Keep the default scope configuration: the SPA issues same-origin
            // requests, so both `Origin` and `Referer` normalize to the site
            // origin and the token stays bound to this deployment.
            allow_scope_from_body: false,
            ..CaptchaConfig::default()
        }))
    }
}
