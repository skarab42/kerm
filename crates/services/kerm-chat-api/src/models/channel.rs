//! Channel, membership, sidebar category, and unread calculation models.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::quirks::{empty_array_or_map, null_or_default, optional_uuid};

/// Mattermost/kChat channel kind (`O`, `P`, `D`, `G`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
pub enum ChannelType {
    /// Public open channel (`"O"`).
    #[serde(rename = "O")]
    Public,
    /// Private channel (`"P"`).
    #[serde(rename = "P")]
    Private,
    /// 1-on-1 direct message (`"D"`).
    #[serde(rename = "D")]
    Direct,
    /// Group direct message (`"G"`).
    #[serde(rename = "G")]
    Group,
}

/// Channel metadata returned by `GET /api/v4/users/me/teams/:teamId/channels`.
#[derive(Debug, Clone, Deserialize)]
pub struct Channel {
    /// Channel UUID.
    pub id: Uuid,
    /// Parent team UUID (absent on direct messages).
    #[serde(default, deserialize_with = "optional_uuid")]
    pub team_id: Option<Uuid>,
    /// Channel kind.
    #[serde(rename = "type")]
    pub kind: ChannelType,
    /// Display name (may be empty for DMs, where `name` holds `<uuid>__<uuid>`).
    pub display_name: String,
    /// Slug name (or `<userA>__<userB>` for DMs).
    pub name: String,
    /// Optional channel topic/header.
    #[serde(default)]
    pub header: Option<String>,
    /// Optional channel purpose.
    #[serde(default)]
    pub purpose: Option<String>,
    /// Timestamp (ms) of the latest post.
    #[serde(default, deserialize_with = "null_or_default")]
    pub last_post_at: u64,
    /// Timestamp (ms) of the latest root post.
    #[serde(default, deserialize_with = "null_or_default")]
    pub last_root_post_at: u64,
    /// Total message count in the channel.
    #[serde(default, deserialize_with = "null_or_default")]
    pub total_msg_count: u64,
    /// Total root message count in the channel (used under Collapsed Reply Threads).
    #[serde(default, deserialize_with = "null_or_default")]
    pub total_msg_count_root: u64,
    /// Optional creator user UUID.
    #[serde(default, deserialize_with = "optional_uuid")]
    pub creator_id: Option<Uuid>,
}

/// Per-channel membership snapshot returned by `GET /api/v4/users/me/teams/:teamId/channels/members`.
#[derive(Debug, Clone, Deserialize)]
pub struct ChannelMember {
    /// Channel UUID.
    pub channel_id: Uuid,
    /// Member user UUID.
    pub user_id: Uuid,
    /// Timestamp (ms) when the user last viewed this channel.
    #[serde(default, deserialize_with = "null_or_default")]
    pub last_viewed_at: u64,
    /// Read message count.
    #[serde(default, deserialize_with = "null_or_default")]
    pub msg_count: u64,
    /// Unread mention count.
    #[serde(default, deserialize_with = "null_or_default")]
    pub mention_count: u64,
    /// Read root message count.
    #[serde(default, deserialize_with = "null_or_default")]
    pub msg_count_root: u64,
    /// Unread root mention count.
    #[serde(default, deserialize_with = "null_or_default")]
    pub mention_count_root: u64,
    /// Urgent mention count.
    #[serde(default, deserialize_with = "null_or_default")]
    pub urgent_mention_count: u64,
    /// Notification properties (handles PHP empty array `[]`).
    #[serde(default, deserialize_with = "empty_array_or_map")]
    pub notify_props: BTreeMap<String, Value>,
}

impl ChannelMember {
    /// Returns `true` when the channel is muted (`notify_props.mark_unread == "mention"`).
    #[must_use]
    pub fn is_muted(&self) -> bool {
        self.notify_props.get("mark_unread").and_then(Value::as_str) == Some("mention")
    }
}

/// Derived unread and mention counts for a single channel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChannelUnreadSummary {
    /// Total unread messages (`total_msg_count - msg_count`).
    pub unread_count: u64,
    /// Unread root messages (`total_msg_count_root - msg_count_root`).
    pub unread_root_count: u64,
    /// Total unread mentions.
    pub mention_count: u64,
    /// Unread root mentions.
    pub mention_root_count: u64,
    /// Urgent unread mentions.
    pub urgent_mention_count: u64,
    /// Convenience flag indicating unread CRT root activity (root messages or root/urgent mentions).
    pub has_unread: bool,
}

/// Computes per-channel unread and mention counts from [`Channel`] and [`ChannelMember`].
///
/// Infomaniak kChat returns `404` on `/users/me/channels/:id/unread`, so unreads must be
/// derived from the channel totals and membership snapshot. Under Collapsed Reply Threads
/// (CRT, enabled by default on kChat), `has_unread` reflects unread **root** messages and
/// root/urgent mentions only; thread replies are tracked separately in the Threads view.
#[must_use]
pub const fn compute_channel_unread(
    channel: &Channel,
    member: &ChannelMember,
) -> ChannelUnreadSummary {
    let unread_count = channel.total_msg_count.saturating_sub(member.msg_count);
    let unread_root_count = channel
        .total_msg_count_root
        .saturating_sub(member.msg_count_root);
    let has_unread =
        unread_root_count > 0 || member.mention_count_root > 0 || member.urgent_mention_count > 0;

    ChannelUnreadSummary {
        unread_count,
        unread_root_count,
        mention_count: member.mention_count,
        mention_root_count: member.mention_count_root,
        urgent_mention_count: member.urgent_mention_count,
        has_unread,
    }
}

/// Team-level unread summary returned by `GET /api/v4/users/me/teams/unread`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct TeamUnread {
    /// Team UUID.
    pub team_id: Uuid,
    /// Unread message count across the team.
    pub msg_count: u64,
    /// Unread mention count across the team.
    pub mention_count: u64,
    /// Unread root message count.
    #[serde(default)]
    pub msg_count_root: Option<u64>,
    /// Unread root mention count.
    #[serde(default)]
    pub mention_count_root: Option<u64>,
    /// Urgent mention count.
    #[serde(default, deserialize_with = "null_or_default")]
    pub urgent_mention_count: u64,
}

/// Sidebar channel category returned by `GET /api/v4/users/me/teams/:teamId/channels/categories`.
#[derive(Debug, Clone, Deserialize)]
pub struct ChannelCategory {
    /// Category identifier.
    pub id: String,
    /// Owner user UUID (present on kChat category responses).
    #[serde(default, deserialize_with = "optional_uuid")]
    pub user_id: Option<Uuid>,
    /// Parent team UUID (present on kChat category responses).
    #[serde(default, deserialize_with = "optional_uuid")]
    pub team_id: Option<Uuid>,
    /// Category kind (`favorites`, `channels`, `direct_messages`, `custom`, etc.).
    #[serde(rename = "type")]
    pub kind: String,
    /// Display label.
    pub display_name: String,
    /// Ordered channel UUIDs in this category.
    #[serde(default, deserialize_with = "null_or_default")]
    pub channel_ids: Vec<Uuid>,
    /// Whether the category is muted.
    #[serde(default, deserialize_with = "null_or_default")]
    pub muted: bool,
    /// Whether the category is collapsed.
    #[serde(default, deserialize_with = "null_or_default")]
    pub collapsed: bool,
}

/// Per-channel unread/mute preference for `notify_props.mark_unread`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelMarkUnread {
    /// Unmuted: mark channel unread on all new messages (`"all"`).
    All,
    /// Muted: only surface direct mentions (`"mention"`).
    Mention,
}

impl ChannelMarkUnread {
    /// Returns the wire string representation (`"all"` or `"mention"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        const LABELS: [&str; 2] = ["all", "mention"];
        LABELS[self as usize]
    }
}

/// Request body for `PUT /api/v4/channels/:channelId/members/:userId/notify_props`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct UpdateChannelNotifyPropsRequest {
    /// Target channel UUID.
    pub channel_id: Uuid,
    /// Target member user UUID.
    pub user_id: Uuid,
    /// Desired `mark_unread` value (`"all"` or `"mention"`).
    pub mark_unread: ChannelMarkUnread,
}

/// Request body for `PUT /api/v4/users/me/teams/:teamId/channels/categories/:categoryId`.
///
/// kChat's Laravel validation requires both `collapsed` and `muted` alongside the category metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateChannelCategoryRequest {
    /// Category identifier.
    pub id: String,
    /// Owner user UUID.
    pub user_id: Uuid,
    /// Parent team UUID.
    pub team_id: Uuid,
    /// Category kind (`custom`, etc.).
    #[serde(rename = "type")]
    pub kind: String,
    /// Display label.
    pub display_name: String,
    /// Whether the category is collapsed.
    pub collapsed: bool,
    /// Whether the category is muted.
    pub muted: bool,
    /// Ordered channel UUIDs in this category.
    pub channel_ids: Vec<Uuid>,
}

/// Wrapper returned by `GET /api/v4/users/me/teams/:teamId/channels/categories`.
#[derive(Debug, Clone, Deserialize)]
pub struct ChannelCategoriesResponse {
    /// Category definitions.
    #[serde(default, deserialize_with = "null_or_default")]
    pub categories: Vec<ChannelCategory>,
    /// Preferred display order of category IDs.
    #[serde(default, deserialize_with = "null_or_default")]
    pub order: Vec<String>,
}

/// Response returned by `POST /api/v4/channels/members/me/view`.
#[derive(Debug, Clone, Deserialize)]
pub struct ViewChannelResponse {
    /// Status text (usually `"OK"`).
    pub status: String,
    /// Updated `last_viewed_at` timestamps keyed by channel ID (handles PHP `[]`).
    #[serde(default, deserialize_with = "empty_array_or_map")]
    pub last_viewed_at_times: BTreeMap<String, u64>,
}
