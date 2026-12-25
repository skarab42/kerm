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
    /// Space-separated Mattermost/kChat role tokens (e.g. `"system_user"`, `"system_guest"`).
    #[serde(default, deserialize_with = "null_or_default")]
    pub roles: String,
    /// Whether this account is a bot (handles PHP `bool | 0 | 1 | null`).
    #[serde(default, deserialize_with = "php_bool")]
    pub is_bot: bool,
    /// Optional public avatar URL (`https://avatar.storage.infomaniak.com/...`).
    #[serde(default)]
    pub public_picture_url: Option<String>,
    /// Arbitrary user properties (contains `customStatus` when set; handles PHP `[]`).
    #[serde(default, deserialize_with = "empty_array_or_map")]
    pub props: BTreeMap<String, Value>,
    /// Notification properties (`mention_keys`, `first_name`, etc.; handles PHP `[]`).
    #[serde(default, deserialize_with = "empty_array_or_map")]
    pub notify_props: BTreeMap<String, Value>,
}

impl CurrentUser {
    /// Returns the best display name for chat headers (`nickname` if non-empty, else `username`).
    #[must_use]
    pub fn display_label(&self) -> &str {
        resolve_display_label(self.nickname.as_deref(), &self.username)
    }

    /// Returns `true` when this user holds the `system_guest` role.
    #[must_use]
    pub fn is_guest(&self) -> bool {
        self.roles
            .split_whitespace()
            .any(|role| role == "system_guest")
    }

    /// Extracts the active [`CustomStatus`] from `props.customStatus` (handles both JSON object
    /// and string-encoded JSON payloads), returning `Ok(None)` if unset or empty.
    ///
    /// # Errors
    ///
    /// Returns [`serde_json::Error`] if `props.customStatus` is present but malformed.
    pub fn custom_status(&self) -> Result<Option<CustomStatus>, serde_json::Error> {
        let Some(raw) = self.props.get("customStatus") else {
            return Ok(None);
        };
        let parsed: CustomStatus = match raw {
            Value::Null => return Ok(None),
            Value::String(s) if s.trim().is_empty() => return Ok(None),
            Value::String(s) => serde_json::from_str(s)?,
            other => serde_json::from_value(other.clone())?,
        };
        Ok((!parsed.is_empty()).then_some(parsed))
    }
}

/// User-defined custom status with optional emoji shortcode and text
/// (`PUT`/`DELETE /api/v4/users/me/status/custom`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomStatus {
    /// Emoji shortcode without colons (e.g. `"rocket"`, `"palm_tree"`).
    #[serde(default, deserialize_with = "null_or_default")]
    pub emoji: String,
    /// Human-readable status text (e.g. `"In a meeting"`).
    #[serde(default, deserialize_with = "null_or_default")]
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
    /// Whether this account is a bot (handles PHP `bool | 0 | 1 | null`).
    #[serde(default, deserialize_with = "php_bool")]
    pub is_bot: bool,
    /// Deletion timestamp in Unix milliseconds (`0` when active).
    #[serde(default, deserialize_with = "null_or_default")]
    pub delete_at: u64,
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

/// User preference record returned by `GET /api/v4/users/me/preferences` and sent to
/// `PUT /api/v4/users/me/preferences` or `POST /api/v4/users/me/preferences/delete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserPreference {
    /// Owner user UUID.
    pub user_id: Uuid,
    /// Preference category (e.g. `"flagged_post"`, `"sidebar_settings"`).
    pub category: String,
    /// Preference key name.
    pub name: String,
    /// String-encoded preference value.
    #[serde(default, deserialize_with = "null_or_default")]
    pub value: String,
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{CurrentUser, CustomStatus, User};

    #[test]
    fn user_is_bot_handles_php_bool_variants() -> Result<(), serde_json::Error> {
        for (raw, expected) in [
            (json!(true), true),
            (json!(false), false),
            (json!(1), true),
            (json!(0), false),
            (json!(null), false),
        ] {
            let user: User = serde_json::from_value(json!({
                "id": "00000000-0000-0000-0000-000000000002",
                "username": "ci-bot",
                "is_bot": raw,
            }))?;
            assert_eq!(user.is_bot, expected, "for is_bot={raw}");
        }
        let omitted: User = serde_json::from_value(json!({
            "id": "00000000-0000-0000-0000-000000000002",
            "username": "human",
        }))?;
        assert!(!omitted.is_bot);
        Ok(())
    }

    #[test]
    fn custom_status_accepts_null_fields_and_errors_on_malformed_json()
    -> Result<(), serde_json::Error> {
        let with_null: CurrentUser = serde_json::from_value(json!({
            "id": "00000000-0000-0000-0000-000000000001",
            "user_id": 1,
            "username": "alice",
            "props": { "customStatus": "{\"emoji\":null,\"text\":\"Busy\"}" }
        }))?;
        assert_eq!(
            with_null.custom_status()?,
            Some(CustomStatus {
                emoji: String::new(),
                text: "Busy".to_owned(),
            })
        );

        let cleared_empty: CurrentUser = serde_json::from_value(json!({
            "id": "00000000-0000-0000-0000-000000000001",
            "user_id": 1,
            "username": "alice",
            "props": { "customStatus": "" }
        }))?;
        assert_eq!(cleared_empty.custom_status()?, None);

        let cleared_null: CurrentUser = serde_json::from_value(json!({
            "id": "00000000-0000-0000-0000-000000000001",
            "user_id": 1,
            "username": "alice",
            "props": { "customStatus": null }
        }))?;
        assert_eq!(cleared_null.custom_status()?, None);

        let malformed: CurrentUser = serde_json::from_value(json!({
            "id": "00000000-0000-0000-0000-000000000001",
            "user_id": 1,
            "username": "alice",
            "props": { "customStatus": "{not-valid-json" }
        }))?;
        assert!(malformed.custom_status().is_err());
        Ok(())
    }

    #[test]
    fn current_user_is_guest_matches_system_guest_role_token() -> Result<(), serde_json::Error> {
        for (raw_roles, expected) in [
            (Some(json!("system_guest")), true),
            (Some(json!("system_user system_guest team_guest")), true),
            (Some(json!("system_user team_user")), false),
            (Some(json!("system_guest_extra")), false),
            (Some(json!("")), false),
            (Some(json!(null)), false),
            (None, false),
        ] {
            let mut payload = json!({
                "id": "00000000-0000-0000-0000-000000000001",
                "user_id": 1,
                "username": "alice",
            });
            if let Some(roles) = raw_roles {
                payload["roles"] = roles;
            }
            let user: CurrentUser = serde_json::from_value(payload)?;
            assert_eq!(user.is_guest(), expected, "for roles={:?}", user.roles);
        }
        Ok(())
    }
}
