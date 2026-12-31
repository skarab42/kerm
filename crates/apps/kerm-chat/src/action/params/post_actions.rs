//! Parameter and payload types for post actions (copy kinds and mark-post-unread).

use kerm_chat_api::{Subdomain, models::post::PostPriority};
use kerm_chat_core::{drafts::DraftClearPolicy, loader::ForwardPostDestination};
use uuid::Uuid;

/// Distinguishes clipboard copy targets so the runtime emits a specific localized confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CopyKind {
    /// Selected message text body (or webhook attachment summary).
    Text,
    /// Fenced code block extracted from the selected message.
    CodeBlock,
    /// Canonical kChat permalink URL (`/pl/<uuid>`).
    Permalink,
    /// Canonical kChat channel permalink URL (`/channels/<name>`).
    ChannelPermalink,
    /// Raw post UUID string.
    PostId,
    /// Previewed text/code content inside `Overlay::MediaPreview`.
    PreviewContent,
    /// Raw Markdown content of a post's RHS info card (`props.card`).
    InfoCard,
}

/// Parameters for marking a channel unread starting from `post_id`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct MarkPostUnreadParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Active team ID for post-mutation channel badge refresh.
    pub(crate) team_id: Uuid,
    /// Channel containing `post_id`.
    pub(crate) channel_id: Uuid,
    /// Authenticated user ID.
    pub(crate) user_id: Uuid,
    /// Target post ID to mark unread from.
    pub(crate) post_id: Uuid,
    /// Previous `unread_divider_at` watermark retained for rollback on API failure.
    pub(crate) prev_unread_divider_at: Option<u64>,
}

/// Parameters for marking all unread channels and threads in a workspace as read (`Alt+Esc`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct MarkAllReadParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Active team ID for marking followed threads read.
    pub(crate) team_id: Uuid,
    /// Unread channel IDs to mark viewed.
    pub(crate) channel_ids: Vec<Uuid>,
    /// Whether to also mark all followed threads as read.
    pub(crate) include_threads: bool,
}

/// Parameters for pinning or unpinning a post.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SetPostPinnedParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Request fencing ID.
    pub(crate) request_id: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Target post ID.
    pub(crate) post_id: Uuid,
    /// Desired pinned state (`true` = pin, `false` = unpin).
    pub(crate) pinned: bool,
}

/// Parameters for loading pinned posts in a channel (`GET /api/v4/channels/:channelId/pinned`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct LoadPinnedPostsParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Request fencing ID.
    pub(crate) request_id: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Target channel ID.
    pub(crate) channel_id: Uuid,
}

/// Parameters for acknowledging or unacknowledging a post.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SetPostAcknowledgementParams {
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
    /// Desired acknowledgement state (`true` = acknowledge, `false` = unacknowledge).
    pub(crate) acknowledged: bool,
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
    /// Optional message priority and acknowledgement/persistent-notification flags.
    pub(crate) priority: Option<PostPriority>,
    /// Draft-clear policy captured at submission time.
    pub(crate) draft_policy: DraftClearPolicy,
}

/// Parameters for forwarding a post to an existing channel or newly created 1-on-1 DM.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ForwardPostParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Modal request fencing ID.
    pub(crate) request_id: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Target channel or new 1-on-1 DM destination.
    pub(crate) destination: ForwardPostDestination,
    /// Formatted destination display label (`#channel`, `🔒 channel`, `@user`).
    pub(crate) target_label: String,
    /// Final assembled message body (optional comment + permalink URL).
    pub(crate) message: String,
}

/// Parameters for moving a thread to another public or private channel.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct MoveThreadParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Modal request fencing ID.
    pub(crate) request_id: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Thread root post ID being moved.
    pub(crate) root_post_id: Uuid,
    /// Source channel ID currently containing the thread.
    pub(crate) source_channel_id: Uuid,
    /// Destination public or private channel ID.
    pub(crate) target_channel_id: Uuid,
    /// Formatted destination display label (`#channel` or `🔒 channel`).
    pub(crate) target_label: String,
}

/// Parameters for loading a post's edit history (`GET /api/v4/posts/:postId/edit_history`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct LoadPostEditHistoryParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Modal request fencing ID.
    pub(crate) request_id: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Target post ID whose edit history is fetched.
    pub(crate) post_id: Uuid,
}

/// Parameters for restoring a post to a previous version (`POST /api/v4/posts/:postId/restore/:versionId`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RestorePostVersionParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Modal request fencing ID.
    pub(crate) request_id: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Target post ID being restored.
    pub(crate) post_id: Uuid,
    /// Historical revision UUID to restore.
    pub(crate) version_id: Uuid,
    /// Chronological 1-based version number for confirmation toast display.
    pub(crate) version_number: usize,
}
