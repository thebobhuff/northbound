//! Account configuration. Secrets are referenced by environment-variable NAME,
//! never stored in the config file and never hardcoded. No credentials ship
//! with this project; the user supplies their own at runtime.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImapConfig {
    pub account_id: String,
    pub email: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub username: String,
    /// Name of the env var holding the password / app password.
    pub password_env: String,
}

impl ImapConfig {
    pub fn password(&self) -> anyhow::Result<String> {
        std::env::var(&self.password_env)
            .map_err(|_| anyhow::anyhow!("env var {} (IMAP password) is not set", self.password_env))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphConfig {
    pub account_id: String,
    /// Azure AD app (client) ID the user registered for this app.
    pub client_id: String,
    /// "common", "consumers", "organizations", or a tenant GUID.
    pub tenant: String,
    /// Path to the token cache file written by the device-code flow.
    pub token_cache_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleConfig {
    pub account_id: String,
    /// Path to a JSON file { "access_token": "...", } refreshed by the user's
    /// own OAuth flow (Google OAuth is wired the same way as Graph's; see README).
    pub token_file_path: String,
}

impl GoogleConfig {
    pub fn access_token(&self) -> anyhow::Result<String> {
        let raw = std::fs::read_to_string(&self.token_file_path)?;
        let v: serde_json::Value = serde_json::from_str(&raw)?;
        v.get("access_token")
            .and_then(|t| t.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| anyhow::anyhow!("token file has no access_token"))
    }
}
