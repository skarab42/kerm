//! Shared UI-agnostic chat domain types, constants, and pure helpers.

use std::{
    collections::{HashMap, HashSet},
    hash::BuildHasher,
};

use kerm_chat_api::models::{
    channel::{Channel, ChannelCategory, ChannelMember, ChannelType},
    conference::Conference,
    draft::Draft,
    emoji::CustomEmoji,
    scheduled::ScheduledPost,
    server::Server,
    user::{CurrentUser, PresenceState, User},
};
use uuid::Uuid;

use crate::{command::ServerCommand, loader::UnreadThreadsTotals, sidebar::HiddenConversations};

/// Maximum number of users in a Mattermost/kChat group message (including the current user).
pub const MAX_USERS_IN_GM: usize = kerm_chat_api::validation::MAX_GROUP_CHANNEL_USERS;

/// Maximum number of other users selectable alongside the current user when creating a GM (`7`).
pub const MAX_GM_PEERS: usize = MAX_USERS_IN_GM - 1;

/// Maximum number of root posts kept in memory for the active channel buffer.
pub const MAX_CHANNEL_POSTS_BUFFER: usize = 500;

/// Maximum number of posts kept in memory for an open thread buffer (including the root post).
pub const MAX_THREAD_POSTS_BUFFER: usize = MAX_CHANNEL_POSTS_BUFFER;

/// Page size requested when fetching initial or older channel posts.
pub const POSTS_PAGE_SIZE: u16 = 50;

/// Initial workspace data loaded asynchronously on startup or workspace switch.
#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "DTO carrying independent workspace capability and user preference flags"
)]
pub struct WorkspaceSnapshot {
    /// All workspaces accessible by the authenticated user.
    pub servers: Vec<Server>,
    /// Index into `servers` for the active workspace.
    pub active_server_idx: usize,
    /// Authenticated user profile for the active workspace.
    pub me: CurrentUser,
    /// Channels visible to the user in the active workspace.
    pub channels: Vec<Channel>,
    /// Channel membership records (unread counts, mute flags, read timestamps).
    pub members: Vec<ChannelMember>,
    /// Sidebar channel categories.
    pub categories: Vec<ChannelCategory>,
    /// Ordered category IDs.
    pub category_order: Vec<String>,
    /// Cached user profiles referenced by channels and DMs.
    pub users: Vec<User>,
    /// Initial user presence map (`online`, `away`, `dnd`, `offline`).
    pub statuses: HashMap<Uuid, PresenceState>,
    /// Unread threads and mentions badge totals for the active workspace.
    pub unread_threads_totals: UnreadThreadsTotals,
    /// Server-synced drafts for the active workspace.
    pub drafts: Vec<Draft>,
    /// Server-synced scheduled posts for the active workspace.
    pub scheduled_posts: Vec<ScheduledPost>,
    /// Post IDs bookmarked/flagged by the current user.
    pub flagged_post_ids: HashSet<Uuid>,
    /// Custom workspace emojis.
    pub custom_emojis: Vec<CustomEmoji>,
    /// Normalized server-advertised slash commands for the active workspace.
    pub server_commands: Vec<ServerCommand>,
    /// Whether custom date/time reminders are permitted by the workspace cloud plan.
    pub reminder_custom_date: bool,
    /// Maximum number of custom sidebar categories allowed by the workspace plan (`None` = unlimited).
    pub sidebar_categories_limit: Option<u32>,
    /// Whether the user's `show_unread_section` sidebar preference is enabled.
    pub show_unread_section: bool,
    /// DM peers and GM channels explicitly hidden from the sidebar via user preferences.
    pub hidden_conversations: HiddenConversations,
    /// Whether the user's `display_settings / collapse_previews` preference is enabled.
    pub collapse_previews: bool,
    /// Maximum allowed post length in Unicode characters (`MaxPostSize`).
    pub max_post_size: usize,
    /// Whether the workspace exposes the authenticated external image proxy (`HasImageProxy`).
    pub has_image_proxy: bool,
    /// Active kMeet conferences visible in the workspace.
    pub active_conferences: Vec<Conference>,
}

impl WorkspaceSnapshot {
    /// Creates a minimal snapshot for `servers` and `me` with empty collections and default
    /// workspace limits and sidebar preferences.
    #[must_use]
    pub fn minimal(servers: Vec<Server>, me: CurrentUser) -> Self {
        Self {
            servers,
            active_server_idx: 0,
            me,
            channels: Vec::new(),
            members: Vec::new(),
            categories: Vec::new(),
            category_order: Vec::new(),
            users: Vec::new(),
            statuses: HashMap::new(),
            unread_threads_totals: UnreadThreadsTotals::default(),
            drafts: Vec::new(),
            scheduled_posts: Vec::new(),
            flagged_post_ids: HashSet::new(),
            custom_emojis: Vec::new(),
            server_commands: Vec::new(),
            reminder_custom_date: true,
            sidebar_categories_limit: None,
            show_unread_section: false,
            hidden_conversations: HiddenConversations::default(),
            collapse_previews: false,
            max_post_size: crate::validation::DEFAULT_MAX_POST_SIZE,
            has_image_proxy: false,
            active_conferences: Vec::new(),
        }
    }
}

/// Extracts the other user's UUID from a kChat DM channel slug (`<uuid_a>__<uuid_b>`).
///
/// For a Self-DM (`<me>__<me>`), returns `Some(me)`.
#[must_use]
pub fn dm_peer_id(channel_name: &str, me_id: Option<Uuid>) -> Option<Uuid> {
    let (left, right) = channel_name.split_once("__")?;
    let a = Uuid::parse_str(left).ok()?;
    let b = Uuid::parse_str(right).ok()?;
    match me_id {
        Some(me) if a == me => Some(b),
        Some(me) if b == me => Some(a),
        _ => Some(a),
    }
}

/// Returns `true` when `channel` is a 1-on-1 Self-DM (`<me>__<me>`) for `me_id`.
#[must_use]
pub fn is_self_dm(channel: &Channel, me_id: Option<Uuid>) -> bool {
    channel.kind == ChannelType::Direct
        && me_id.is_some()
        && dm_peer_id(&channel.name, me_id) == me_id
}

/// Returns `true` when `channel` is a 1-on-1 DM with another user whose account is deactivated
/// (`delete_at > 0`). Self-DMs are never considered deactivated.
#[must_use]
pub fn is_deactivated_dm<S: BuildHasher>(
    channel: &Channel,
    me_id: Option<Uuid>,
    users: &HashMap<Uuid, User, S>,
) -> bool {
    if channel.kind != ChannelType::Direct {
        return false;
    }
    let Some(peer_id) = dm_peer_id(&channel.name, me_id) else {
        return false;
    };
    if Some(peer_id) == me_id {
        return false;
    }
    users.get(&peer_id).is_some_and(|user| user.delete_at > 0)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn channel(kind: &str, name: &str) -> Result<Channel, serde_json::Error> {
        serde_json::from_value(json!({
            "id": Uuid::from_u128(99),
            "team_id": Uuid::from_u128(1),
            "type": kind,
            "display_name": "",
            "name": name,
        }))
    }

    fn user(id: Uuid, username: &str, delete_at: u64) -> Result<User, serde_json::Error> {
        serde_json::from_value(json!({
            "id": id,
            "username": username,
            "delete_at": delete_at,
        }))
    }

    #[test]
    fn is_self_dm_matches_only_direct_channels_with_me_on_both_sides()
    -> Result<(), serde_json::Error> {
        let me = Uuid::from_u128(10);
        let peer = Uuid::from_u128(11);
        let self_dm = channel("D", &format!("{me}__{me}"))?;
        let peer_dm = channel("D", &format!("{me}__{peer}"))?;
        let public = channel("O", &format!("{me}__{me}"))?;

        assert!(is_self_dm(&self_dm, Some(me)));
        assert!(!is_self_dm(&self_dm, None));
        assert!(!is_self_dm(&peer_dm, Some(me)));
        assert!(!is_self_dm(&public, Some(me)));
        Ok(())
    }

    #[test]
    fn is_deactivated_dm_requires_deactivated_non_self_peer() -> Result<(), serde_json::Error> {
        let me = Uuid::from_u128(10);
        let active_peer = Uuid::from_u128(11);
        let inactive_peer = Uuid::from_u128(12);

        let mut users = HashMap::new();
        users.insert(me, user(me, "me", 1_700_000_000_000)?);
        users.insert(active_peer, user(active_peer, "alice", 0)?);
        users.insert(
            inactive_peer,
            user(inactive_peer, "bob", 1_700_000_000_000)?,
        );

        let self_dm = channel("D", &format!("{me}__{me}"))?;
        let active_dm = channel("D", &format!("{me}__{active_peer}"))?;
        let deactivated_dm = channel("D", &format!("{me}__{inactive_peer}"))?;
        let public = channel("O", &format!("{me}__{inactive_peer}"))?;

        assert!(is_deactivated_dm(&deactivated_dm, Some(me), &users));
        assert!(!is_deactivated_dm(&active_dm, Some(me), &users));
        assert!(!is_deactivated_dm(&self_dm, Some(me), &users));
        assert!(!is_deactivated_dm(&public, Some(me), &users));
        Ok(())
    }
}
