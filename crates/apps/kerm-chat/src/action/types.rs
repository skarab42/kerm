//! TEA action, effect, and workspace snapshot type definitions.

use std::collections::HashMap;

use crossterm::event::{KeyEvent, MouseEvent};
use kerm_chat_api::{
    BearerToken, Subdomain,
    models::{
        channel::{Channel, ChannelCategory, ChannelMember},
        emoji::CustomEmoji,
        post::{Post, PostList, Reaction},
        server::Server,
        thread::ThreadSummary,
        user::{CurrentUser, CustomStatus, PresenceState, User, UserStatus},
    },
};
use kerm_chat_rt::{RealtimeEvent, WorkspaceSubscription};
use kerm_tui::ThemePreset;
use uuid::Uuid;

use crate::{
    attachments::PendingAttachment,
    loader::{ChannelsRefreshSnapshot, SendAttachmentsParams},
    state::{LoadedThreadPage, MediaPreviewContent, PreviewSource},
};

/// Parameters for loading a channel's latest posts.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PostLoadParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) channel_id: Uuid,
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
    pub(crate) channel_id: Uuid,
    pub(crate) root_post_id: Uuid,
    pub(crate) message: String,
}

/// Parameters for marking a thread as read up to `timestamp_ms`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct MarkThreadReadParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) team_id: Uuid,
    pub(crate) thread_id: Uuid,
    pub(crate) timestamp_ms: u64,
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

/// Parameters for downloading (and optionally opening) a file attachment.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DownloadAttachmentParams {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) file_id: String,
    pub(crate) filename: String,
    pub(crate) open_after: bool,
}

/// Initial workspace data loaded asynchronously on startup.
#[derive(Debug)]
pub(crate) struct WorkspaceSnapshot {
    pub(crate) servers: Vec<Server>,
    pub(crate) active_server_idx: usize,
    pub(crate) me: CurrentUser,
    pub(crate) channels: Vec<Channel>,
    pub(crate) members: Vec<ChannelMember>,
    pub(crate) categories: Vec<ChannelCategory>,
    pub(crate) users: Vec<User>,
    pub(crate) statuses: HashMap<Uuid, PresenceState>,
    pub(crate) unread_threads: Vec<ThreadSummary>,
    pub(crate) custom_emojis: Vec<CustomEmoji>,
}

/// Input events processed by [`super::reduce`].
#[derive(Debug)]
pub(crate) enum Action {
    Key(KeyEvent),
    Mouse(MouseEvent),
    Paste(String),
    WorkspaceLoaded {
        generation: u64,
        snapshot: Box<WorkspaceSnapshot>,
    },
    ChannelPostsLoaded {
        channel_id: Uuid,
        request_id: u64,
        posts: PostList,
        users: Vec<User>,
        reset_scroll: bool,
    },
    OlderPostsLoaded {
        channel_id: Uuid,
        request_id: u64,
        posts: PostList,
        users: Vec<User>,
    },
    OlderPostsFailed {
        channel_id: Uuid,
        request_id: u64,
        message: String,
    },
    PostSent(Box<Post>),
    ThreadLoaded(Box<LoadedThreadPage>),
    ThreadLoadFailed {
        generation: u64,
        channel_id: Uuid,
        root_post_id: Uuid,
        request_id: u64,
        is_older_page: bool,
        message: String,
    },
    ThreadReplySent {
        generation: u64,
        post: Box<Post>,
    },
    PostUpdated(Box<Post>),
    PostDeleted {
        channel_id: Uuid,
        post_id: Uuid,
    },
    ReactionAdded(Reaction),
    ReactionRemoved {
        post_id: Uuid,
        user_id: Uuid,
        emoji_name: String,
    },
    ChannelsRefreshed {
        generation: u64,
        snapshot: Box<ChannelsRefreshSnapshot>,
    },
    StatusesRefreshed {
        generation: u64,
        statuses: HashMap<Uuid, PresenceState>,
    },
    StatusUpdated {
        generation: u64,
        status: UserStatus,
    },
    CustomStatusUpdated {
        generation: u64,
        status: Option<CustomStatus>,
    },
    ClipboardImageRead {
        in_thread: bool,
        result: Result<Option<PendingAttachment>, String>,
    },
    MediaNotice {
        is_error: bool,
        message: String,
    },
    MediaPreviewLoaded {
        request_id: u64,
        content: MediaPreviewContent,
    },
    MarkViewedFailed {
        channel_id: Uuid,
        post_id: Uuid,
    },
    Realtime {
        generation: u64,
        event: RealtimeEvent,
    },
    Tick,
    AuthFailed {
        generation: u64,
        reason: String,
        env_path_display: String,
    },
    ApiError {
        generation: u64,
        channel_id: Option<Uuid>,
        request_id: Option<u64>,
        message: String,
    },
}

/// Side effects requested by [`super::reduce`] and executed by the async runtime.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    ConnectWithToken {
        token: BearerToken,
        save_token: bool,
        generation: u64,
    },
    StartRealtime {
        generation: u64,
        subscription: WorkspaceSubscription,
    },
    StopRealtime,
    WatchChannel {
        subdomain: Subdomain,
        channel_id: Uuid,
    },
    SendTyping {
        channel_id: Uuid,
        user_id: Uuid,
    },
    LoadChannelPosts(PostLoadParams),
    LoadOlderPosts(OlderPostsParams),
    SendMessage {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        message: String,
    },
    SendMessageWithAttachments(SendAttachmentsParams),
    ReadClipboardImage {
        in_thread: bool,
    },
    DownloadAttachment(DownloadAttachmentParams),
    OpenUrl(String),
    LoadMediaPreview {
        generation: u64,
        request_id: u64,
        subdomain: Subdomain,
        source: PreviewSource,
    },
    LoadPostThread(ThreadLoadParams),
    SendThreadReply(ThreadReplyParams),
    MarkThreadRead(MarkThreadReadParams),
    EditPost {
        generation: u64,
        subdomain: Subdomain,
        post_id: Uuid,
        message: String,
    },
    DeletePost {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        post_id: Uuid,
    },
    AddReaction(ReactionParams),
    RemoveReaction(ReactionParams),
    RefreshChannels {
        generation: u64,
        subdomain: Subdomain,
        team_id: Uuid,
    },
    RefreshStatuses {
        generation: u64,
        subdomain: Subdomain,
        user_ids: Vec<Uuid>,
    },
    MarkChannelViewed {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        post_id: Uuid,
    },
    SwitchWorkspace {
        subdomain: Subdomain,
        generation: u64,
    },
    SaveTheme(ThemePreset),
    SaveCommandHistory(Vec<String>),
    SaveCollapsedSections(Vec<String>),
    UpdateStatus {
        generation: u64,
        subdomain: Subdomain,
        user_id: Uuid,
        status: PresenceState,
    },
    SetCustomStatus {
        generation: u64,
        subdomain: Subdomain,
        status: CustomStatus,
    },
    ClearCustomStatus {
        generation: u64,
        subdomain: Subdomain,
    },
}
