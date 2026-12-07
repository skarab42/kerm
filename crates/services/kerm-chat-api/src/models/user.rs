//! User profile and presence status models.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::quirks::{empty_array_or_map, null_or_default, php_bool};

/// Authenticated user record returned by `GET /api/v4/users/me`.
#[derive(Debug, Clone, Deserialize)]
pub struct CurrentUser {
    /// Team-scoped user UUID (`presence-teamUser.<id>`).
    pub id: Uuid,
    /// Numeric Infomaniak account user ID (`presence-user.<user_id>`).
    pub user_id: u64,
    /// Username handle.
    pub username: String,
    /// Optional email address.
    #[serde(default)]
    pub email: Option<String>,
    /// Optional first name.
    #[serde(default)]
    pub first_name: Option<String>,
    /// Optional last name.
    #[serde(default)]
    pub last_name: Option<String>,
    /// Optional display nickname.
    #[serde(default)]
    pub nickname: Option<String>,
    /// Optional UI locale string.
    #[serde(default)]
    pub locale: Option<String>,
    /// Whether this account is a bot.
    #[serde(default, deserialize_with = "null_or_default")]
    pub is_bot: bool,
    /// Optional public avatar URL (`https://avatar.storage.infomaniak.com/...`).
    #[serde(default)]
    pub public_picture_url: Option<String>,
    /// Arbitrary user properties (contains `customStatus` when set; handles PHP `[]`).
    #[serde(default, deserialize_with = "empty_array_or_map")]
    pub props: BTreeMap<String, Value>,
}

impl CurrentUser {
    /// Returns the best display name for chat headers (`nickname` if non-empty, else `username`).
    #[must_use]
    pub fn display_label(&self) -> &str {
        resolve_display_label(self.nickname.as_deref(), &self.username)
    }

    /// Extracts the active [`CustomStatus`] from `props.customStatus` (handles both JSON object
    /// and string-encoded JSON payloads), returning `None` if unset or empty.
    #[must_use]
    pub fn custom_status(&self) -> Option<CustomStatus> {
        let raw = self.props.get("customStatus")?;
        let parsed: CustomStatus = match raw {
            Value::String(s) => serde_json::from_str(s).ok()?,
            other => serde_json::from_value(other.clone()).ok()?,
        };
        (!parsed.is_empty()).then_some(parsed)
    }
}

/// User-defined custom status with optional emoji shortcode and text
/// (`PUT`/`DELETE /api/v4/users/me/status/custom`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomStatus {
    /// Emoji shortcode without colons (e.g. `"rocket"`, `"palm_tree"`).
    #[serde(default)]
    pub emoji: String,
    /// Human-readable status text (e.g. `"In a meeting"`).
    #[serde(default)]
    pub text: String,
}

impl CustomStatus {
    /// Returns `true` when both `emoji` and `text` are blank.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.emoji.trim().is_empty() && self.text.trim().is_empty()
    }
}

/// Workspace user profile returned by `POST /api/v4/users/ids`.
#[derive(Debug, Clone, Deserialize)]
pub struct User {
    /// Team-scoped user UUID.
    pub id: Uuid,
    /// Optional numeric Infomaniak account user ID.
    #[serde(default)]
    pub user_id: Option<u64>,
    /// Username handle.
    pub username: String,
    /// Optional first name.
    #[serde(default)]
    pub first_name: Option<String>,
    /// Optional last name.
    #[serde(default)]
    pub last_name: Option<String>,
    /// Optional display nickname.
    #[serde(default)]
    pub nickname: Option<String>,
    /// Whether this account is a bot.
    #[serde(default, deserialize_with = "null_or_default")]
    pub is_bot: bool,
    /// Optional public avatar URL.
    #[serde(default)]
    pub public_picture_url: Option<String>,
}

impl User {
    /// Returns the best display name for chat headers (`nickname` if non-empty, else `username`).
    #[must_use]
    pub fn display_label(&self) -> &str {
        resolve_display_label(self.nickname.as_deref(), &self.username)
    }
}

fn resolve_display_label<'a>(nickname: Option<&'a str>, username: &'a str) -> &'a str {
    if let Some(nick) = nickname.map(str::trim)
        && !nick.is_empty()
    {
        return nick;
    }
    username
}

/// Presence status of a workspace user returned by `POST /api/v4/users/status/ids`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct UserStatus {
    /// Team-scoped user UUID.
    pub user_id: Uuid,
    /// Presence state (`online`, `away`, `dnd`, `offline`, or custom).
    pub status: PresenceState,
    /// Whether the user manually set this status (handles PHP `bool | 0 | 1`).
    #[serde(default, deserialize_with = "php_bool")]
    pub manual: bool,
    /// Last activity timestamp in Unix milliseconds.
    #[serde(default)]
    pub last_activity_at: Option<u64>,
}

/// Request payload for `PUT /api/v4/users/me/status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateUserStatusRequest {
    /// Team-scoped user UUID of the authenticated user.
    pub user_id: Uuid,
    /// Target presence state (`online`, `away`, `dnd`, `offline`).
    pub status: PresenceState,
}

/// Known presence states with a lossless fallback for unknown server values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresenceState {
    /// User is online and active.
    Online,
    /// User is away / idle.
    Away,
    /// User is in Do Not Disturb mode.
    Dnd,
    /// User is offline.
    Offline,
    /// Unrecognized status string from server.
    Other(String),
}

impl PresenceState {
    /// Standard user-selectable presence states in canonical UI order.
    pub const STANDARD: &[Self] = &[Self::Online, Self::Away, Self::Dnd, Self::Offline];

    /// Parses one of the standard presence state names case-insensitively.
    #[must_use]
    pub fn parse_standard(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "online" => Some(Self::Online),
            "away" => Some(Self::Away),
            "dnd" => Some(Self::Dnd),
            "offline" => Some(Self::Offline),
            _ => None,
        }
    }

    /// Returns the wire string representation of this presence state.
    #[must_use]
    pub const fn as_str(&self) -> &str {
        match self {
            Self::Online => "online",
            Self::Away => "away",
            Self::Dnd => "dnd",
            Self::Offline => "offline",
            Self::Other(raw) => raw.as_str(),
        }
    }
}

impl Serialize for PresenceState {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for PresenceState {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Ok(match raw.as_str() {
            "online" => Self::Online,
            "away" => Self::Away,
            "dnd" => Self::Dnd,
            "offline" => Self::Offline,
            _ => Self::Other(raw),
        })
    }
}
