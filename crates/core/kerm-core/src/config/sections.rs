//! Shared `[auth]` and `[ui]` configuration sections in `<config_dir>/kerm/config.toml`.

use serde::{Deserialize, Serialize};

use super::UpdateCheckFrequency;

/// Secret storage backend preference under `[auth]` in `config.toml`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthBackend {
    /// Persist tokens in `<config_dir>/kerm/.env` (`0600` on Unix).
    Env,
    /// Prefer the OS keyring when available, falling back to `.env`.
    #[default]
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
    /// Selected UI theme preset name (e.g. `"kerm"`, `"kerm-light"`, `"laurent"`, `"tokyo-night"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    /// Optional preferred UI locale (`"en"` or `"fr"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    /// Automatic background update check cadence (defaults to [`UpdateCheckFrequency::Daily`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_check: Option<UpdateCheckFrequency>,
    /// Whether reduced-motion accessibility mode is enabled (`false` when omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reduced_motion: Option<bool>,
    /// Whether automatic terminal light/dark color-scheme switching (DEC Mode 2031) is enabled
    /// (`true` when omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme_auto: Option<bool>,
}

impl UiConfig {
    /// Returns the effective automatic update check frequency (`Daily` when omitted).
    #[must_use]
    pub const fn update_check_frequency(&self) -> UpdateCheckFrequency {
        if let Some(freq) = self.update_check {
            freq
        } else {
            UpdateCheckFrequency::Daily
        }
    }

    /// Returns whether reduced-motion mode is enabled (`false` when omitted).
    #[must_use]
    pub const fn reduced_motion_enabled(&self) -> bool {
        matches!(self.reduced_motion, Some(true))
    }

    /// Returns whether automatic terminal light/dark theme switching is enabled (`true` when
    /// omitted).
    #[must_use]
    pub const fn theme_auto_enabled(&self) -> bool {
        !matches!(self.theme_auto, Some(false))
    }
}
