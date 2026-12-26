//! Parameter payload structs carried by TEA effect variants.

use kerm_chat_api::{PostPageCursor, Subdomain, models::channel::UpdateChannelNotifyPropsRequest};
use kerm_chat_core::{domain::ThreadsFilter, drafts::DraftClearPolicy};
use uuid::Uuid;

mod category;
mod channel_lifecycle;
mod command;
mod dm;
mod post_actions;
mod reminder;
mod scheduled;

pub(crate) use self::{
    category::{
        CategoriesUpdateOrigin, CategoriesUpdateParams, CategoryOrderUpdateParams,
        CategoryUpdateOrigin, CategoryUpdateParams, CreateCategoryParams, DeleteCategoryParams,
        MarkChannelsReadParams, SetShowUnreadSectionParams,
    },
    channel_lifecycle::{BrowseChannelsParams, ConvertGroupMessageParams, SwitcherChannelsParams},
    command::ExecuteCommandParams,
    dm::{
        CreateDirectChannelParams, CreateGroupChannelParams, SearchGroupChannelsParams,
        SearchMentionUsersParams, SearchUsersParams, SetConversationVisibilityParams,
    },
    post_actions::{
        CopyKind, LoadPinnedPostsParams, MarkAllReadParams, MarkPostUnreadParams,
        SetPostAcknowledgementParams, SetPostPinnedParams,
    },
    reminder::{DeleteReminderParams, LoadRemindersParams, SetPostReminderParams},
    scheduled::{
        CreateScheduledPostParams, DeleteScheduledPostParams, SendScheduledNowParams,
        UpdateScheduledPostParams,
    },
};

/// Parameters for loading a channel's posts (`Latest` or `Around(post_id)`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PostLoadParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Target channel ID.
    pub(crate) channel_id: Uuid,
    /// Pagination cursor (`Latest` or `Around`).
    pub(crate) cursor: PostPageCursor,
    /// Request fencing ID.
    pub(crate) request_id: u64,
    /// Whether to reset scroll position to the bottom.
    pub(crate) reset_scroll: bool,
}

/// Parameters for paginating older channel posts before `before`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct OlderPostsParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Target channel ID.
    pub(crate) channel_id: Uuid,
    /// Anchor post ID to paginate strictly before.
    pub(crate) before: Uuid,
    /// Request fencing ID.
    pub(crate) request_id: u64,
}

/// Parameters for paginating newer channel posts after `after`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NewerPostsParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Target channel ID.
    pub(crate) channel_id: Uuid,
    /// Anchor post ID to paginate strictly after.
    pub(crate) after: Uuid,
    /// Request fencing ID.
    pub(crate) request_id: u64,
}

/// Parameters for loading a post thread (initial page or older replies).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ThreadLoadParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Channel containing the thread.
    pub(crate) channel_id: Uuid,
    /// Root post ID of the thread.
    pub(crate) root_post_id: Uuid,
    /// Optional oldest reply ID for upward thread pagination.
    pub(crate) from_post: Option<Uuid>,
    /// Request fencing ID.
    pub(crate) request_id: u64,
    /// `true` for live/realtime refreshes that coalesce in flight; `false` for explicit opens/pages.
    pub(crate) coalesce: bool,
}

/// Parameters for sending a plain text reply in a thread.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ThreadReplyParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Authenticated sender user ID.
    pub(crate) sender_user_id: Uuid,
    /// Channel containing the thread.
    pub(crate) channel_id: Uuid,
    /// Root post ID of the thread.
    pub(crate) root_post_id: Uuid,
    /// Reply message text.
    pub(crate) message: String,
    /// Draft-clear policy captured at submit time.
    pub(crate) draft_policy: DraftClearPolicy,
}

/// Parameters for marking a thread as read up to `timestamp_ms`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct MarkThreadReadParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Active team ID.
    pub(crate) team_id: Uuid,
    /// Target thread root post ID.
    pub(crate) thread_id: Uuid,
    /// Read cursor timestamp in Unix milliseconds.
    pub(crate) timestamp_ms: u64,
    /// Whether API failures should surface an error banner.
    pub(crate) surface_errors: bool,
}

/// Parameters for loading a page of followed threads in the dedicated Threads view.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ThreadsListLoadParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Active team ID.
    pub(crate) team_id: Uuid,
    /// Tab filter (`All` or `Unread`).
    pub(crate) filter: ThreadsFilter,
    /// Optional pagination cursor (last thread ID from previous page).
    pub(crate) before: Option<Uuid>,
    /// Request fencing ID.
    pub(crate) request_id: u64,
    /// `true` for live/realtime refreshes that coalesce in flight; `false` for explicit opens/pages.
    pub(crate) coalesce: bool,
}

/// Parameters for marking a thread as unread starting from `post_id`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct MarkThreadUnreadParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Active team ID.
    pub(crate) team_id: Uuid,
    /// Target thread root post ID.
    pub(crate) thread_id: Uuid,
    /// Post ID to mark as first unread.
    pub(crate) post_id: Uuid,
}

/// Parameters for following or unfollowing a thread.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SetThreadFollowingParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Active team ID.
    pub(crate) team_id: Uuid,
    /// Target thread root post ID.
    pub(crate) thread_id: Uuid,
    /// Whether to follow (`true`) or unfollow (`false`).
    pub(crate) following: bool,
}

/// Parameters for adding or removing an emoji reaction on a post.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ReactionParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Authenticated user ID.
    pub(crate) user_id: Uuid,
    /// Target post ID.
    pub(crate) post_id: Uuid,
    /// Emoji shortcode name without colons.
    pub(crate) emoji_name: String,
}

/// Source of a per-channel `notify_props` update, controlling confirmation UX.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChannelNotifyOrigin {
    /// Quick mute/unmute toggle (`/mute`, `/unmute`, sidebar `m`).
    MuteToggle,
    /// Full preferences save from the Channel Notifications modal (`/notify channel`, sidebar `n`).
    PreferencesModal,
}

/// Parameters for updating per-channel notification properties via `PUT .../notify_props`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ChannelNotifyPropsParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Typed `notify_props` request payload.
    pub(crate) request: UpdateChannelNotifyPropsRequest,
    /// Origin used to choose the confirmation banner and modal close behavior.
    pub(crate) origin: ChannelNotifyOrigin,
}

/// Parameters for upserting a server-synced channel or thread draft.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct UpsertDraftParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Authenticated user ID.
    pub(crate) user_id: Uuid,
    /// Target channel ID.
    pub(crate) channel_id: Uuid,
    /// Optional root post ID for thread reply drafts.
    pub(crate) root_id: Option<Uuid>,
    /// Draft message text.
    pub(crate) message: String,
}

/// Parameters for deleting a server-synced channel or thread draft.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DeleteDraftParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Authenticated user ID.
    pub(crate) user_id: Uuid,
    /// Target channel ID.
    pub(crate) channel_id: Uuid,
    /// Optional root post ID for thread reply drafts.
    pub(crate) root_id: Option<Uuid>,
    /// Draft message text retained for rollback on failure.
    pub(crate) message: String,
    /// Draft `update_at` timestamp retained for rollback on failure.
    pub(crate) update_at: u64,
}

/// Parameters for downloading (and optionally opening) a file attachment.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DownloadAttachmentParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Server file identifier.
    pub(crate) file_id: String,
    /// Display filename.
    pub(crate) filename: String,
    /// `true` to save to private temp cache and open in OS default app; `false` to save in Downloads.
    pub(crate) open_after: bool,
}

/// Parameters for searching posts or files across a workspace team.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SearchPostsParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Request fencing ID.
    pub(crate) request_id: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Active team ID.
    pub(crate) team_id: Uuid,
    /// Search query string.
    pub(crate) terms: String,
    /// Zero-based page index.
    pub(crate) page: u32,
    /// Whether to combine terms with OR instead of AND (used by Recent Mentions).
    pub(crate) is_or_search: bool,
    /// Optional client timezone offset in seconds from UTC (used by date operators).
    pub(crate) time_zone_offset: Option<i32>,
}

/// Parameters for loading the authenticated user's flagged/saved posts in a team.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct FlaggedPostsParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Request fencing ID.
    pub(crate) request_id: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Active team ID.
    pub(crate) team_id: Uuid,
    /// `true` for silent realtime background refreshes; `false` for explicit Saved-tab loads.
    pub(crate) background: bool,
}

/// Parameters for flagging or unflagging a post.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SetPostFlaggedParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Request fencing ID.
    pub(crate) request_id: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Authenticated user ID.
    pub(crate) user_id: Uuid,
    /// Target post ID.
    pub(crate) post_id: Uuid,
    /// Desired bookmark state (`true` = flagged/saved).
    pub(crate) flagged: bool,
}

/// Bundled TEA effect parameters for uploading attachments and creating a post.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SendAttachmentsParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Optional authenticated sender user ID.
    pub(crate) sender_user_id: Option<Uuid>,
    /// Target channel ID.
    pub(crate) channel_id: Uuid,
    /// Optional root post ID for thread replies.
    pub(crate) root_post_id: Option<Uuid>,
    /// Message text body.
    pub(crate) message: String,
    /// Pending attachments to upload before creating the post.
    pub(crate) attachments: Vec<kerm_chat_core::attachments::PendingAttachment>,
    /// Draft-clear policy captured at submission time.
    pub(crate) draft_policy: DraftClearPolicy,
}
