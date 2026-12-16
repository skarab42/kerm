//! Shared UI-agnostic chat domain types, constants, and pure helpers.

use std::collections::{HashMap, HashSet};

use kerm_chat_api::models::{
    channel::{Channel, ChannelCategory, ChannelMember},
    draft::Draft,
    emoji::CustomEmoji,
    server::Server,
    user::{CurrentUser, PresenceState, User},
};
use uuid::Uuid;

use crate::loader::UnreadThreadsTotals;

/// Maximum number of root posts kept in memory for the active channel buffer.
pub const MAX_CHANNEL_POSTS_BUFFER: usize = 500;

/// Page size requested when fetching initial or older channel posts.
pub const POSTS_PAGE_SIZE: u16 = 50;

/// Controls whether a successful post send should delete the target's saved draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftClearPolicy {
    /// Never delete a saved draft (e.g. `/msg` or `/me`).
    Keep,
    /// Delete the draft only if it still matches the snapshot captured at submit time
    /// or the sent message itself (e.g. flushed while in flight).
    IfUnchanged(Option<String>),
}

/// Initial workspace data loaded asynchronously on startup or workspace switch.
#[derive(Debug)]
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
    /// Post IDs bookmarked/flagged by the current user.
    pub flagged_post_ids: HashSet<Uuid>,
    /// Custom workspace emojis.
    pub custom_emojis: Vec<CustomEmoji>,
}

/// Extracts the other user's UUID from a kChat DM channel slug (`<uuid_a>__<uuid_b>`).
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
