//! Workspace discovery (`GET /api/v4/users/me/servers`) models.

use serde::{Deserialize, Deserializer};
use uuid::Uuid;

use crate::{Subdomain, quirks::optional_uuid};

/// Discovered kChat workspace (team) returned by `GET /api/v4/users/me/servers`.
#[derive(Debug, Clone, Deserialize)]
pub struct Server {
    /// Team UUID.
    pub id: Uuid,
    /// Validated workspace subdomain (`<name>.kchat.infomaniak.com`).
    pub name: Subdomain,
    /// Human-readable workspace name.
    pub display_name: String,
    /// Optional workspace description.
    #[serde(default)]
    pub description: Option<String>,
    /// Infomaniak product identifier.
    #[serde(default)]
    pub product_id: Option<i64>,
    /// Infomaniak account identifier.
    #[serde(default)]
    pub account_id: Option<i64>,
    /// kSuite plan/pack name.
    #[serde(default)]
    pub pack_name: Option<String>,
    /// User identifier (either team UUID or numeric Infomaniak user ID).
    #[serde(default)]
    pub user_id: Option<ServerUserId>,
    /// Role string within the workspace.
    #[serde(default)]
    pub role: Option<String>,
    /// Normalized presence status string.
    #[serde(default, deserialize_with = "deserialize_server_status")]
    pub status: Option<String>,
    /// Optional unread/mention badge counters.
    #[serde(default, deserialize_with = "deserialize_server_badges")]
    pub badges: Option<ServerBadges>,
    /// Optional embedded team user summary.
    #[serde(default)]
    pub user: Option<ServerUser>,
    /// Optional alternate team UUID.
    #[serde(default, deserialize_with = "optional_uuid")]
    pub team_id: Option<Uuid>,
}

impl Server {
    /// Returns the canonical team UUID for workspace-scoped API and Pusher calls.
    #[must_use]
    pub fn effective_team_id(&self) -> Uuid {
        self.team_id.unwrap_or(self.id)
    }
}

/// User identifier in a server discovery record (UUID or numeric Infomaniak ID).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum ServerUserId {
    /// Team-scoped 36-character UUID.
    Uuid(Uuid),
    /// Numeric Infomaniak account user ID.
    Numeric(u64),
}

/// Embedded user summary inside [`Server`].
#[derive(Debug, Clone, Deserialize)]
pub struct ServerUser {
    /// Team-scoped user UUID.
    pub id: Uuid,
    /// Numeric Infomaniak account user ID.
    #[serde(default)]
    pub user_id: Option<u64>,
    /// Username handle.
    #[serde(default)]
    pub username: Option<String>,
    /// First name.
    #[serde(default)]
    pub first_name: Option<String>,
    /// Last name.
    #[serde(default)]
    pub last_name: Option<String>,
    /// Display nickname.
    #[serde(default)]
    pub nickname: Option<String>,
}

/// Normalized unread/mention badges on a [`Server`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ServerBadges {
    /// Mention badge count.
    pub mentions: Option<u64>,
    /// Unread message count.
    pub unreads: Option<u64>,
    /// Total badge count.
    pub total: Option<u64>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawServerStatus {
    Text(String),
    Object { status: String },
}

fn deserialize_server_status<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<RawServerStatus>::deserialize(deserializer)?;
    Ok(match raw {
        Some(RawServerStatus::Text(s) | RawServerStatus::Object { status: s }) if !s.is_empty() => {
            Some(s)
        }
        _ => None,
    })
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawServerBadges {
    Total(u64),
    Object {
        mentions: Option<u64>,
        unreads: Option<u64>,
        total: Option<u64>,
    },
}

fn deserialize_server_badges<'de, D>(deserializer: D) -> Result<Option<ServerBadges>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<RawServerBadges>::deserialize(deserializer)?;
    Ok(raw.map(|value| match value {
        RawServerBadges::Total(total) => ServerBadges {
            mentions: None,
            unreads: None,
            total: Some(total),
        },
        RawServerBadges::Object {
            mentions,
            unreads,
            total,
        } => ServerBadges {
            mentions,
            unreads,
            total,
        },
    }))
}
