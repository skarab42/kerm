//! Channel, membership, sidebar category, and unread calculation models.

mod notify_props;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

pub use self::notify_props::{
    ChannelAutoFollowThreads, ChannelIgnoreMentions, ChannelMarkUnread, ChannelNotifyLevel,
    ChannelNotifyProps, ChannelThreadNotify, UpdateChannelNotifyPropsRequest,
};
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
        self.parsed_notify_props().is_muted()
    }

    /// Parses the member's raw `notify_props` map into typed per-channel preferences.
    #[must_use]
    pub fn parsed_notify_props(&self) -> ChannelNotifyProps {
        ChannelNotifyProps::from_map(&self.notify_props)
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

impl ChannelCategory {
    /// Builds an [`UpdateChannelCategoryRequest`] preserving all existing category fields,
    /// falling back to `default_user_id` / `default_team_id` when absent on the category and
    /// applying optional `collapsed` / `muted` overrides.
    #[must_use]
    pub fn to_update_request(
        &self,
        default_user_id: Uuid,
        default_team_id: Uuid,
        collapsed: Option<bool>,
        muted: Option<bool>,
    ) -> UpdateChannelCategoryRequest {
        UpdateChannelCategoryRequest {
            id: self.id.clone(),
            user_id: self.user_id.unwrap_or(default_user_id),
            team_id: self.team_id.unwrap_or(default_team_id),
            kind: self.kind.clone(),
            display_name: self.display_name.clone(),
            collapsed: collapsed.unwrap_or(self.collapsed),
            muted: muted.unwrap_or(self.muted),
            channel_ids: self.channel_ids.clone(),
        }
    }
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

/// Per-channel statistics returned by `GET /api/v4/channels/:channelId/stats`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct ChannelStats {
    /// Channel UUID.
    pub channel_id: Uuid,
    /// Total number of members in the channel.
    #[serde(default, deserialize_with = "null_or_default")]
    pub member_count: u64,
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::{ChannelCategory, ChannelStats, UpdateChannelCategoryRequest};

    #[test]
    fn channel_category_to_update_request_preserves_fields_and_applies_fallbacks_and_overrides() {
        let cat_user = Uuid::from_u128(1);
        let cat_team = Uuid::from_u128(2);
        let default_user = Uuid::from_u128(10);
        let default_team = Uuid::from_u128(20);
        let ch_a = Uuid::from_u128(100);
        let ch_b = Uuid::from_u128(101);

        let full = ChannelCategory {
            id: "cat-1".to_owned(),
            user_id: Some(cat_user),
            team_id: Some(cat_team),
            kind: "custom".to_owned(),
            display_name: "Ops".to_owned(),
            channel_ids: vec![ch_a, ch_b],
            muted: false,
            collapsed: true,
        };
        assert_eq!(
            full.to_update_request(default_user, default_team, None, Some(true)),
            UpdateChannelCategoryRequest {
                id: "cat-1".to_owned(),
                user_id: cat_user,
                team_id: cat_team,
                kind: "custom".to_owned(),
                display_name: "Ops".to_owned(),
                collapsed: true,
                muted: true,
                channel_ids: vec![ch_a, ch_b],
            }
        );

        let without_ids = ChannelCategory {
            user_id: None,
            team_id: None,
            ..full
        };
        assert_eq!(
            without_ids.to_update_request(default_user, default_team, Some(false), None),
            UpdateChannelCategoryRequest {
                id: "cat-1".to_owned(),
                user_id: default_user,
                team_id: default_team,
                kind: "custom".to_owned(),
                display_name: "Ops".to_owned(),
                collapsed: false,
                muted: false,
                channel_ids: vec![ch_a, ch_b],
            }
        );
    }

    #[test]
    fn channel_stats_deserializes_standard_and_nullable_member_count()
    -> Result<(), serde_json::Error> {
        let ch_id = Uuid::from_u128(42);
        let full: ChannelStats = serde_json::from_str(&format!(
            r#"{{"channel_id":"{ch_id}","member_count":17,"guest_count":2,"pinnedpost_count":1}}"#
        ))?;
        assert_eq!(
            full,
            ChannelStats {
                channel_id: ch_id,
                member_count: 17,
            }
        );

        let missing: ChannelStats =
            serde_json::from_str(&format!(r#"{{"channel_id":"{ch_id}"}}"#))?;
        assert_eq!(missing.member_count, 0);

        let null_count: ChannelStats = serde_json::from_str(&format!(
            r#"{{"channel_id":"{ch_id}","member_count":null}}"#
        ))?;
        assert_eq!(null_count.member_count, 0);
        Ok(())
    }
}
