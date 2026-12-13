//! Automatic update check frequency preference and environment opt-out helper.

use serde::{Deserialize, Serialize};

/// Environment variable that disables automatic startup update checks when set to a non-empty value.
pub const ENV_NO_UPDATE_CHECK: &str = "KERM_NO_UPDATE_CHECK";

/// Seconds in one day (24 hours).
const SECS_PER_DAY: u64 = 86_400;

/// Seconds in one week (7 days).
const SECS_PER_WEEK: u64 = 604_800;

/// Frequency of automatic background update checks under `[ui]` in `config.toml`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateCheckFrequency {
    /// Check for updates on every startup.
    Startup,
    /// Check for updates at most once every 24 hours (default).
    #[default]
    Daily,
    /// Check for updates at most once every 7 days.
    Weekly,
    /// Disable automatic background update checks.
    Off,
}

impl UpdateCheckFrequency {
    /// All supported frequencies ordered from most frequent to disabled.
    pub const ALL: [Self; 4] = [Self::Startup, Self::Daily, Self::Weekly, Self::Off];

    /// Canonical lowercase configuration string for this frequency.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        const NAMES: [&str; 4] = ["startup", "daily", "weekly", "off"];
        NAMES[self as usize]
    }

    /// Parses a frequency name case-insensitively (trimming surrounding whitespace).
    #[must_use]
    pub fn parse_name(raw: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|freq| freq.as_str().eq_ignore_ascii_case(raw.trim()))
    }

    /// Minimum elapsed seconds between automatic update checks, or `None` when disabled.
    #[must_use]
    pub const fn min_interval_secs(self) -> Option<u64> {
        match self {
            Self::Startup => Some(0),
            Self::Daily => Some(SECS_PER_DAY),
            Self::Weekly => Some(SECS_PER_WEEK),
            Self::Off => None,
        }
    }
}

/// Returns `true` when `KERM_NO_UPDATE_CHECK` is set to any non-empty value.
#[must_use]
pub fn env_disable_update_check() -> bool {
    std::env::var_os(ENV_NO_UPDATE_CHECK).is_some_and(|value| !value.is_empty())
}
