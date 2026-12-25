//! Channel, membership, sidebar category, and unread calculation models.

mod category;
mod lifecycle;
mod members;
mod notify_props;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

pub use self::{
    category::{
        BatchUpdatedCategory, CategorySorting, ChannelCategoriesResponse, ChannelCategory,
        CreateChannelCategoryRequest, UpdateChannelCategoryRequest,
    },
    lifecycle::{
        ConvertGroupMessageRequest, CreateChannelRequest, PatchChannelRequest,
        SearchChannelsRequest, UpdateChannelPrivacyRequest,
    },
    members::{ChannelGroup, PendingGuestInvite, UpdateSchemeRolesRequest},
    notify_props::{
        ChannelAutoFollowThreads, ChannelIgnoreMentions, ChannelMarkUnread, ChannelNotifyLevel,
        ChannelNotifyProps, ChannelThreadNotify, UpdateChannelNotifyPropsRequest,
    },
};
pub(crate) use self::{lifecycle::SearchChannelsResponse, members::ChannelGroupsResponse};
use crate::quirks::{empty_array_or_map, null_or_default, optional_uuid, php_bool};

/// Mattermost/kChat channel kind (`O`, `P`, `D`, `G`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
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
    /// Timestamp (ms) when the channel was archived/soft-deleted (`0` when active).
    #[serde(default, deserialize_with = "null_or_default")]
    pub delete_at: u64,
}

impl Channel {
    /// Returns `true` when the channel has been archived (`delete_at > 0`).
    #[must_use]
    pub const fn is_archived(&self) -> bool {
        self.delete_at > 0
    }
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
    /// Space-separated Mattermost/kChat role names (e.g. `"channel_user channel_admin"`).
    #[serde(default, deserialize_with = "null_or_default")]
    pub roles: String,
    /// Whether the member has the default channel scheme user role.
    #[serde(default, deserialize_with = "php_bool")]
    pub scheme_user: bool,
    /// Whether the member has the channel scheme admin role.
    #[serde(default, deserialize_with = "php_bool")]
    pub scheme_admin: bool,
    /// Whether the member has the channel scheme guest role.
    #[serde(default, deserialize_with = "php_bool")]
    pub scheme_guest: bool,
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

    /// Returns `true` when the member holds channel administrator privileges via `scheme_admin`
    /// or the `"channel_admin"` role token in `roles`.
    #[must_use]
    pub fn is_channel_admin(&self) -> bool {
        self.scheme_admin
            || self
                .roles
                .split_whitespace()
                .any(|role| role == "channel_admin")
    }

    /// Returns `true` when the member is a guest via `scheme_guest` or the `"channel_guest"` /
    /// `"system_guest"` role tokens in `roles`.
    #[must_use]
    pub fn is_guest(&self) -> bool {
        self.scheme_guest
            || self
                .roles
                .split_whitespace()
                .any(|role| matches!(role, "channel_guest" | "system_guest"))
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

/// Response returned by `POST /api/v4/channels/members/me/view` and
/// `POST /api/v4/channels/members/me/mark_read`.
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
    /// Number of guest members in the channel.
    #[serde(default, deserialize_with = "null_or_default")]
    pub guest_count: u64,
    /// Number of pinned posts in the channel.
    #[serde(default, deserialize_with = "null_or_default")]
    pub pinnedpost_count: u64,
    /// Number of files shared in the channel.
    #[serde(default, deserialize_with = "null_or_default")]
    pub files_count: u64,
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::{ChannelMember, ChannelStats};

    #[test]
    fn channel_stats_deserializes_all_counts_and_nullable_defaults() -> Result<(), serde_json::Error>
    {
        let ch_id = Uuid::from_u128(42);
        let full: ChannelStats = serde_json::from_str(&format!(
            r#"{{"channel_id":"{ch_id}","member_count":17,"guest_count":2,"pinnedpost_count":3,"files_count":9}}"#
        ))?;
        assert_eq!(
            full,
            ChannelStats {
                channel_id: ch_id,
                member_count: 17,
                guest_count: 2,
                pinnedpost_count: 3,
                files_count: 9,
            }
        );

        let missing: ChannelStats =
            serde_json::from_str(&format!(r#"{{"channel_id":"{ch_id}"}}"#))?;
        assert_eq!(
            missing,
            ChannelStats {
                channel_id: ch_id,
                member_count: 0,
                guest_count: 0,
                pinnedpost_count: 0,
                files_count: 0,
            }
        );

        let null_counts: ChannelStats = serde_json::from_str(&format!(
            r#"{{"channel_id":"{ch_id}","member_count":null,"guest_count":null,"pinnedpost_count":null,"files_count":null}}"#
        ))?;
        assert_eq!(null_counts, missing);
        Ok(())
    }

    #[test]
    fn channel_member_deserializes_roles_and_scheme_flags_with_php_quirks()
    -> Result<(), serde_json::Error> {
        let ch_id = Uuid::from_u128(1);
        let user_id = Uuid::from_u128(2);

        let admin_by_scheme: ChannelMember = serde_json::from_str(&format!(
            r#"{{"channel_id":"{ch_id}","user_id":"{user_id}","roles":null,"scheme_user":1,"scheme_admin":1,"scheme_guest":0}}"#
        ))?;
        assert!(admin_by_scheme.scheme_user);
        assert!(admin_by_scheme.scheme_admin);
        assert!(!admin_by_scheme.scheme_guest);
        assert!(admin_by_scheme.is_channel_admin());
        assert!(!admin_by_scheme.is_guest());

        let admin_by_roles: ChannelMember = serde_json::from_str(&format!(
            r#"{{"channel_id":"{ch_id}","user_id":"{user_id}","roles":"channel_user channel_admin","scheme_admin":false}}"#
        ))?;
        assert!(admin_by_roles.is_channel_admin());
        assert!(!admin_by_roles.is_guest());

        let guest_by_scheme: ChannelMember = serde_json::from_str(&format!(
            r#"{{"channel_id":"{ch_id}","user_id":"{user_id}","scheme_guest":1}}"#
        ))?;
        assert!(!guest_by_scheme.is_channel_admin());
        assert!(guest_by_scheme.is_guest());

        let guest_by_roles: ChannelMember = serde_json::from_str(&format!(
            r#"{{"channel_id":"{ch_id}","user_id":"{user_id}","roles":"channel_guest"}}"#
        ))?;
        assert!(guest_by_roles.is_guest());

        let system_guest: ChannelMember = serde_json::from_str(&format!(
            r#"{{"channel_id":"{ch_id}","user_id":"{user_id}","roles":"system_guest"}}"#
        ))?;
        assert!(system_guest.is_guest());

        let regular: ChannelMember = serde_json::from_str(&format!(
            r#"{{"channel_id":"{ch_id}","user_id":"{user_id}","roles":"channel_user","scheme_user":true,"scheme_admin":null,"scheme_guest":null}}"#
        ))?;
        assert!(!regular.is_channel_admin());
        assert!(!regular.is_guest());
        Ok(())
    }
}
