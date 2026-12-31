//! Persistent `[chat.notifications]` configuration types for `kerm-chat`.

use serde::{Deserialize, Serialize};

/// Notification trigger level persisted under `[chat.notifications]` in `config.toml`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotifyMode {
    /// Never emit desktop/terminal notifications or bell alerts.
    #[default]
    Off,
    /// Notify on DMs, group messages, and direct/channel mentions (`@user`, `@all`, `@here`, `@channel`).
    Mentions,
    /// Notify on every incoming message in non-muted channels.
    All,
}

impl NotifyMode {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde skip_serializing_if requires &T signature"
    )]
    const fn is_default(&self) -> bool {
        matches!(self, Self::Off)
    }

    /// Returns the canonical lowercase TOML/config representation (`off`, `mentions`, `all`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        use NotifyMode::{All, Mentions, Off};
        match self {
            Off => "off",
            Mentions => "mentions",
            All => "all",
        }
    }

    /// Parses a CLI/slash-command argument (`off`, `mentions`, `all`) case-insensitively.
    #[must_use]
    pub fn parse_arg(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("off") {
            Some(Self::Off)
        } else if trimmed.eq_ignore_ascii_case("mentions") {
            Some(Self::Mentions)
        } else if trimmed.eq_ignore_ascii_case("all") {
            Some(Self::All)
        } else {
            None
        }
    }
}

/// Persistent notification preferences stored under `[chat.notifications]` in `config.toml`.
#[expect(
    clippy::struct_excessive_bools,
    reason = "TOML notification preference flags persisted in config.toml"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationConfig {
    /// Trigger level (`off` by default).
    #[serde(default, skip_serializing_if = "NotifyMode::is_default")]
    pub mode: NotifyMode,
    /// Emit desktop or terminal OSC notifications when `mode != Off` (default `true`).
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub desktop: bool,
    /// Ring the terminal bell (`\x07`) when `mode != Off` (default `false`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub bell: bool,
    /// Show `(N) kerm-chat` unread badge in the terminal tab/window title (`OSC 0`, default `true`).
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub title_badge: bool,
    /// Include author and truncated message snippet in desktop/terminal alerts (default `true`).
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub preview: bool,
}

impl Default for NotificationConfig {
    fn default() -> Self {
        Self {
            mode: NotifyMode::Off,
            desktop: true,
            bell: false,
            title_badge: true,
            preview: true,
        }
    }
}

impl NotificationConfig {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde skip_serializing_if requires &T signature"
    )]
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

pub(super) const fn default_true() -> bool {
    true
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if requires &T signature"
)]
pub(super) const fn is_true(value: &bool) -> bool {
    *value
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if requires &T signature"
)]
pub(super) const fn is_false(value: &bool) -> bool {
    !*value
}
