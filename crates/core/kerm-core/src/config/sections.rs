//! Shared `[auth]` and `[ui]` configuration sections in `<config_dir>/kerm/config.toml`.

use serde::{Deserialize, Serialize};

use super::UpdateCheckFrequency;

/// Secret storage backend preference under `[auth]` in `config.toml`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthBackend {
    /// Persist tokens in `<config_dir>/kerm/.env` (`0600` on Unix).
    #[default]
    Env,
    /// Prefer the OS keyring when available, falling back to `.env`.
    Auto,
    /// Require the OS keyring (fails explicitly if unavailable).
    Keyring,
}

/// Shared `[auth]` section in `<config_dir>/kerm/config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthConfig {
    /// Preferred secret storage backend (`env`, `auto`, or `keyring`).
    #[serde(default)]
    pub backend: AuthBackend,
}

/// Shared `[ui]` section in `<config_dir>/kerm/config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiConfig {
    /// Selected UI theme preset name (e.g. `"charm"`, `"tokyo"`, `"laurent"`, `"light"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    /// Selected keybinding preset name (e.g. `"default"`, `"vim"`, `"vscode"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keymap: Option<String>,
    /// Optional preferred UI locale (`"en"` or `"fr"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    /// Whether terminal mouse capture is enabled on startup (defaults to `true` when omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mouse: Option<bool>,
    /// Automatic background update check cadence (defaults to [`UpdateCheckFrequency::Daily`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_check: Option<UpdateCheckFrequency>,
}

impl UiConfig {
    /// Returns whether terminal mouse capture is enabled (`true` when `mouse` is omitted).
    #[must_use]
    pub const fn mouse_enabled(&self) -> bool {
        match self.mouse {
            Some(enabled) => enabled,
            None => true,
        }
    }

    /// Returns the effective automatic update check frequency (`Daily` when omitted).
    #[must_use]
    pub const fn update_check_frequency(&self) -> UpdateCheckFrequency {
        if let Some(freq) = self.update_check {
            freq
        } else {
            UpdateCheckFrequency::Daily
        }
    }
}
