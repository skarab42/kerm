//! Pusher channel authorization (`POST /broadcasting/auth`) models.

use std::fmt;

use serde::Deserialize;

/// Signed authorization payload returned by `POST /broadcasting/auth`.
///
/// Redacts `auth` and `shared_secret` in [`fmt::Debug`] to prevent accidental secret leakage.
#[derive(Clone, Deserialize)]
pub struct BroadcastAuth {
    /// Signed Pusher channel auth token (`<app_key>:<signature>`).
    pub auth: String,
    /// Optional JSON-encoded presence channel user data.
    #[serde(default)]
    pub channel_data: Option<String>,
    /// Optional shared secret for encrypted channels.
    #[serde(default)]
    pub shared_secret: Option<String>,
}

impl fmt::Debug for BroadcastAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BroadcastAuth")
            .field("auth", &"[REDACTED]")
            .field("has_channel_data", &self.channel_data.is_some())
            .field("has_shared_secret", &self.shared_secret.is_some())
            .finish()
    }
}
