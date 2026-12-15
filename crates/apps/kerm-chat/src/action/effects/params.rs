//! Parameter payload structs carried by TEA [`super::Effect`] variants.

use kerm_chat_api::{PostPageCursor, Subdomain, models::channel::UpdateChannelCategoryRequest};
use uuid::Uuid;

use crate::{action::DraftClearPolicy, state::ThreadsFilter};

/// Parameters for loading a channel's posts (`Latest` or `Around(post_id)`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PostLoadParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) channel_id: Uuid,
    pub(crate) cursor: PostPageCursor,
    pub(crate) request_id: u64,
    pub(crate) reset_scroll: bool,
}

/// Parameters for paginating older channel posts before `before`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct OlderPostsParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) channel_id: Uuid,
    pub(crate) before: Uuid,
    pub(crate) request_id: u64,
}

/// Parameters for paginating newer channel posts after `after`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NewerPostsParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) channel_id: Uuid,
    pub(crate) after: Uuid,
    pub(crate) request_id: u64,
}

/// Parameters for loading a post thread (initial page or older replies).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ThreadLoadParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) channel_id: Uuid,
    pub(crate) root_post_id: Uuid,
    pub(crate) from_post: Option<Uuid>,
    pub(crate) request_id: u64,
}

/// Parameters for sending a plain text reply in a thread.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ThreadReplyParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) sender_user_id: Uuid,
    pub(crate) channel_id: Uuid,
    pub(crate) root_post_id: Uuid,
    pub(crate) message: String,
    pub(crate) draft_policy: DraftClearPolicy,
}

/// Parameters for marking a thread as read up to `timestamp_ms`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct MarkThreadReadParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) team_id: Uuid,
    pub(crate) thread_id: Uuid,
    pub(crate) timestamp_ms: u64,
    pub(crate) surface_errors: bool,
}

/// Parameters for loading a page of followed threads in the dedicated Threads view.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ThreadsListLoadParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) team_id: Uuid,
    pub(crate) filter: ThreadsFilter,
    pub(crate) before: Option<Uuid>,
    pub(crate) request_id: u64,
}

/// Parameters for marking a thread as unread starting from `post_id`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct MarkThreadUnreadParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) team_id: Uuid,
    pub(crate) thread_id: Uuid,
    pub(crate) post_id: Uuid,
}

/// Parameters for following or unfollowing a thread.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SetThreadFollowingParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) team_id: Uuid,
    pub(crate) thread_id: Uuid,
    pub(crate) following: bool,
}

/// Parameters for adding or removing an emoji reaction on a post.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ReactionParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) user_id: Uuid,
    pub(crate) post_id: Uuid,
    pub(crate) emoji_name: String,
}

/// Parameters for updating a channel's mute state via `notify_props.mark_unread`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ChannelMuteParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) channel_id: Uuid,
    pub(crate) user_id: Uuid,
    pub(crate) muted: bool,
}

/// Parameters for updating a custom sidebar category's mute state.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CategoryMuteParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) team_id: Uuid,
    pub(crate) category: UpdateChannelCategoryRequest,
}

/// Parameters for upserting a server-synced channel or thread draft.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct UpsertDraftParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) user_id: Uuid,
    pub(crate) channel_id: Uuid,
    pub(crate) root_id: Option<Uuid>,
    pub(crate) message: String,
}

/// Parameters for deleting a server-synced channel or thread draft.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DeleteDraftParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) user_id: Uuid,
    pub(crate) channel_id: Uuid,
    pub(crate) root_id: Option<Uuid>,
    pub(crate) message: String,
    pub(crate) update_at: u64,
}

/// Parameters for downloading (and optionally opening) a file attachment.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DownloadAttachmentParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) file_id: String,
    pub(crate) filename: String,
    pub(crate) open_after: bool,
}

/// Parameters for searching posts across a workspace team.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SearchPostsParams {
    pub(crate) generation: u64,
    pub(crate) request_id: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) team_id: Uuid,
    pub(crate) terms: String,
}

/// Parameters for loading the authenticated user's flagged/saved posts in a team.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct FlaggedPostsParams {
    pub(crate) generation: u64,
    pub(crate) request_id: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) team_id: Uuid,
}

/// Parameters for flagging or unflagging a post.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SetPostFlaggedParams {
    pub(crate) generation: u64,
    pub(crate) request_id: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) user_id: Uuid,
    pub(crate) post_id: Uuid,
    pub(crate) flagged: bool,
}

/// Parameters for searching workspace users (`POST /api/v4/users/search`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SearchUsersParams {
    pub(crate) generation: u64,
    pub(crate) request_id: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) team_id: Uuid,
    pub(crate) term: String,
    pub(crate) direct_command: bool,
    pub(crate) pending_message: Option<String>,
}

/// Parameters for creating or retrieving a 1-on-1 direct message channel.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CreateDirectChannelParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) my_user_id: Uuid,
    pub(crate) target_user_id: Uuid,
    pub(crate) pending_message: Option<String>,
}
