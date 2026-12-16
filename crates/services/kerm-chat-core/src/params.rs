//! Parameter payload structs carried by TEA effect variants.

use kerm_chat_api::{PostPageCursor, Subdomain, models::channel::UpdateChannelCategoryRequest};
use uuid::Uuid;

use crate::{domain::ThreadsFilter, model::DraftClearPolicy};

/// Parameters for loading a channel's posts (`Latest` or `Around(post_id)`).
#[derive(Debug, PartialEq, Eq)]
pub struct PostLoadParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Target channel ID.
    pub channel_id: Uuid,
    /// Pagination cursor (`Latest` or `Around`).
    pub cursor: PostPageCursor,
    /// Request fencing ID.
    pub request_id: u64,
    /// Whether to reset scroll position to the bottom.
    pub reset_scroll: bool,
}

/// Parameters for paginating older channel posts before `before`.
#[derive(Debug, PartialEq, Eq)]
pub struct OlderPostsParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Target channel ID.
    pub channel_id: Uuid,
    /// Anchor post ID to paginate strictly before.
    pub before: Uuid,
    /// Request fencing ID.
    pub request_id: u64,
}

/// Parameters for paginating newer channel posts after `after`.
#[derive(Debug, PartialEq, Eq)]
pub struct NewerPostsParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Target channel ID.
    pub channel_id: Uuid,
    /// Anchor post ID to paginate strictly after.
    pub after: Uuid,
    /// Request fencing ID.
    pub request_id: u64,
}

/// Parameters for loading a post thread (initial page or older replies).
#[derive(Debug, PartialEq, Eq)]
pub struct ThreadLoadParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Channel containing the thread.
    pub channel_id: Uuid,
    /// Root post ID of the thread.
    pub root_post_id: Uuid,
    /// Optional oldest reply ID for upward thread pagination.
    pub from_post: Option<Uuid>,
    /// Request fencing ID.
    pub request_id: u64,
}

/// Parameters for sending a plain text reply in a thread.
#[derive(Debug, PartialEq, Eq)]
pub struct ThreadReplyParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Authenticated sender user ID.
    pub sender_user_id: Uuid,
    /// Channel containing the thread.
    pub channel_id: Uuid,
    /// Root post ID of the thread.
    pub root_post_id: Uuid,
    /// Reply message text.
    pub message: String,
    /// Draft-clear policy captured at submit time.
    pub draft_policy: DraftClearPolicy,
}

/// Parameters for marking a thread as read up to `timestamp_ms`.
#[derive(Debug, PartialEq, Eq)]
pub struct MarkThreadReadParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Active team ID.
    pub team_id: Uuid,
    /// Target thread root post ID.
    pub thread_id: Uuid,
    /// Read cursor timestamp in Unix milliseconds.
    pub timestamp_ms: u64,
    /// Whether API failures should surface an error banner.
    pub surface_errors: bool,
}

/// Parameters for loading a page of followed threads in the dedicated Threads view.
#[derive(Debug, PartialEq, Eq)]
pub struct ThreadsListLoadParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Active team ID.
    pub team_id: Uuid,
    /// Tab filter (`All` or `Unread`).
    pub filter: ThreadsFilter,
    /// Optional pagination cursor (last thread ID from previous page).
    pub before: Option<Uuid>,
    /// Request fencing ID.
    pub request_id: u64,
}

/// Parameters for marking a thread as unread starting from `post_id`.
#[derive(Debug, PartialEq, Eq)]
pub struct MarkThreadUnreadParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Active team ID.
    pub team_id: Uuid,
    /// Target thread root post ID.
    pub thread_id: Uuid,
    /// Post ID to mark as first unread.
    pub post_id: Uuid,
}

/// Parameters for following or unfollowing a thread.
#[derive(Debug, PartialEq, Eq)]
pub struct SetThreadFollowingParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Active team ID.
    pub team_id: Uuid,
    /// Target thread root post ID.
    pub thread_id: Uuid,
    /// Whether to follow (`true`) or unfollow (`false`).
    pub following: bool,
}

/// Parameters for adding or removing an emoji reaction on a post.
#[derive(Debug, PartialEq, Eq)]
pub struct ReactionParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Authenticated user ID.
    pub user_id: Uuid,
    /// Target post ID.
    pub post_id: Uuid,
    /// Emoji shortcode name without colons.
    pub emoji_name: String,
}

/// Parameters for updating a channel's mute state via `notify_props.mark_unread`.
#[derive(Debug, PartialEq, Eq)]
pub struct ChannelMuteParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Target channel ID.
    pub channel_id: Uuid,
    /// Authenticated user ID.
    pub user_id: Uuid,
    /// Desired mute state (`true` = muted).
    pub muted: bool,
}

/// Parameters for updating a custom sidebar category's mute state.
#[derive(Debug, PartialEq, Eq)]
pub struct CategoryMuteParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Active team ID.
    pub team_id: Uuid,
    /// Updated category payload.
    pub category: UpdateChannelCategoryRequest,
}

/// Parameters for upserting a server-synced channel or thread draft.
#[derive(Debug, PartialEq, Eq)]
pub struct UpsertDraftParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Authenticated user ID.
    pub user_id: Uuid,
    /// Target channel ID.
    pub channel_id: Uuid,
    /// Optional root post ID for thread reply drafts.
    pub root_id: Option<Uuid>,
    /// Draft message text.
    pub message: String,
}

/// Parameters for deleting a server-synced channel or thread draft.
#[derive(Debug, PartialEq, Eq)]
pub struct DeleteDraftParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Authenticated user ID.
    pub user_id: Uuid,
    /// Target channel ID.
    pub channel_id: Uuid,
    /// Optional root post ID for thread reply drafts.
    pub root_id: Option<Uuid>,
    /// Draft message text retained for rollback on failure.
    pub message: String,
    /// Draft `update_at` timestamp retained for rollback on failure.
    pub update_at: u64,
}

/// Parameters for downloading (and optionally opening) a file attachment.
#[derive(Debug, PartialEq, Eq)]
pub struct DownloadAttachmentParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Server file identifier.
    pub file_id: String,
    /// Display filename.
    pub filename: String,
    /// `true` to save to private temp cache and open in OS default app; `false` to save in Downloads.
    pub open_after: bool,
}

/// Parameters for searching posts across a workspace team.
#[derive(Debug, PartialEq, Eq)]
pub struct SearchPostsParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Request fencing ID.
    pub request_id: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Active team ID.
    pub team_id: Uuid,
    /// Search query string.
    pub terms: String,
}

/// Parameters for loading the authenticated user's flagged/saved posts in a team.
#[derive(Debug, PartialEq, Eq)]
pub struct FlaggedPostsParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Request fencing ID.
    pub request_id: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Active team ID.
    pub team_id: Uuid,
}

/// Parameters for flagging or unflagging a post.
#[derive(Debug, PartialEq, Eq)]
pub struct SetPostFlaggedParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Request fencing ID.
    pub request_id: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Authenticated user ID.
    pub user_id: Uuid,
    /// Target post ID.
    pub post_id: Uuid,
    /// Desired bookmark state (`true` = flagged/saved).
    pub flagged: bool,
}

/// Parameters for searching workspace users (`POST /api/v4/users/search`).
#[derive(Debug, PartialEq, Eq)]
pub struct SearchUsersParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Request fencing ID.
    pub request_id: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Active team ID.
    pub team_id: Uuid,
    /// Search term.
    pub term: String,
    /// Whether this search originated from a direct `/msg <user>` command.
    pub direct_command: bool,
    /// Optional message to send immediately once the DM opens.
    pub pending_message: Option<String>,
}

/// Parameters for creating or retrieving a 1-on-1 direct message channel.
#[derive(Debug, PartialEq, Eq)]
pub struct CreateDirectChannelParams {
    /// Workspace generation fencing counter.
    pub generation: u64,
    /// Target workspace subdomain.
    pub subdomain: Subdomain,
    /// Authenticated user ID.
    pub my_user_id: Uuid,
    /// Target peer user ID.
    pub target_user_id: Uuid,
    /// Optional message to send immediately once the DM opens.
    pub pending_message: Option<String>,
}
