//! TEA action and workspace snapshot type definitions.

mod workspace;

use kerm_chat_api::{
    FileSearchResults, PostSearchResults, ReminderTarget, Subdomain,
    models::{
        channel::Channel,
        post::{Post, PostAcknowledgement, PostList, Reaction},
        thread::UserThreadsResponse,
        user::User,
    },
};
use kerm_chat_core::{
    attachments::PendingAttachment,
    loader::{LoadError, LoadedReminders},
};
use kerm_chat_rt::RealtimeEvent;
use kerm_tui::{
    ColorScheme,
    event::{KeyEvent, MouseEvent},
};
use uuid::Uuid;

pub(crate) use self::workspace::{WorkspaceAction, WorkspaceSnapshot, WorkspaceSwitchOutcome};
use super::drafts::{DraftClearPolicy, DraftDeleteFailure};
use crate::state::{LoadedThreadPage, MediaPreviewContent, ThreadsFilter};

/// Originating workspace, generation, and account identity for a confirmed thread reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReplyOrigin {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) sender_user_id: Uuid,
}
/// Sent post payload paired with the draft-clear policy captured at submission time.
#[derive(Debug)]
pub(crate) struct SentPost {
    pub(crate) post: Post,
    pub(crate) draft_policy: DraftClearPolicy,
}
/// Fencing target for an asynchronous clipboard image read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ClipboardTarget {
    pub(crate) generation: u64,
    pub(crate) channel_id: Uuid,
    pub(crate) root_post_id: Option<Uuid>,
}

/// Input events processed by [`super::reduce`].
#[derive(Debug)]
pub(crate) enum Action {
    Key(KeyEvent),
    Mouse(MouseEvent),
    Paste(String),
    FocusChanged(bool),
    ColorSchemeChanged(ColorScheme),
    Realtime {
        generation: u64,
        event: RealtimeEvent,
    },
    Tick,
    Workspace(WorkspaceAction),
    Post(PostAction),
    Thread(ThreadAction),
    Media(MediaAction),
    Search(SearchAction),
    Dm(DmAction),
    ChannelLifecycle(super::channel_manage::ChannelLifecycleAction),
    MentionSearch(super::mention_search::MentionSearchAction),
    Meet(super::meet::MeetAction),
    Scheduled(super::scheduled::ScheduledAction),
    ChannelInfo(super::channel_info::ChannelInfoAction),
}

/// Channel timeline, post mutation, and reaction result actions.
#[derive(Debug)]
pub(crate) enum PostAction {
    ChannelLoaded {
        channel_id: Uuid,
        request_id: u64,
        posts: PostList,
        users: Vec<User>,
        reset_scroll: bool,
        is_around: bool,
    },
    OlderLoaded {
        channel_id: Uuid,
        request_id: u64,
        posts: PostList,
        users: Vec<User>,
    },
    OlderFailed {
        channel_id: Uuid,
        request_id: u64,
        message: String,
    },
    NewerLoaded {
        channel_id: Uuid,
        request_id: u64,
        posts: PostList,
        users: Vec<User>,
    },
    NewerFailed {
        channel_id: Uuid,
        request_id: u64,
        message: String,
    },
    Sent {
        generation: u64,
        sent: Box<SentPost>,
    },
    Updated(Box<Post>),
    Deleted {
        channel_id: Uuid,
        post_id: Uuid,
    },
    ReactionAdded(Reaction),
    ReactionRemoved {
        post_id: Uuid,
        user_id: Uuid,
        emoji_name: String,
    },
    DraftDeleteFailed(Box<DraftDeleteFailure>),
    ForJumpLoaded {
        generation: u64,
        result: Result<Box<Post>, String>,
    },
    ReminderSet {
        generation: u64,
        post_id: Uuid,
        target: ReminderTarget,
        result: Result<(), LoadError>,
    },
    RemindersLoaded {
        generation: u64,
        result: Result<Box<LoadedReminders>, LoadError>,
    },
    ReminderDeleted {
        generation: u64,
        reminder_id: Uuid,
        result: Result<(), LoadError>,
    },
    MarkedUnread {
        generation: u64,
        subdomain: Subdomain,
        team_id: Uuid,
    },
    MarkUnreadFailed {
        generation: u64,
        channel_id: Uuid,
        prev_unread_divider_at: Option<u64>,
        message: String,
    },
    MarkAllReadCompleted {
        generation: u64,
        failed_count: usize,
    },
    SetPinnedSucceeded {
        generation: u64,
        request_id: u64,
        post_id: Uuid,
    },
    /// `(generation, request_id, post_id, localized_error_message)`.
    SetPinnedFailed(u64, u64, Uuid, String),
    PinnedLoaded {
        generation: u64,
        request_id: u64,
        channel_id: Uuid,
        posts: PostList,
        users: Vec<User>,
    },
    /// `(generation, request_id, channel_id, localized_error_message)`.
    PinnedFailed(u64, u64, Uuid, String),
    /// Result of acknowledging (`Ok(Some(ack))`) or unacknowledging (`Ok(None)`) a post.
    AcknowledgementCompleted {
        generation: u64,
        request_id: u64,
        post_id: Uuid,
        user_id: Uuid,
        result: Result<Option<PostAcknowledgement>, String>,
    },
}

/// Thread loading and reply result actions.
#[derive(Debug)]
pub(crate) enum ThreadAction {
    Loaded(Box<LoadedThreadPage>),
    LoadFailed {
        generation: u64,
        channel_id: Uuid,
        root_post_id: Uuid,
        request_id: u64,
        is_older_page: bool,
        message: String,
    },
    ReplySent {
        origin: ReplyOrigin,
        sent: Box<SentPost>,
    },
    ReplyFailed {
        generation: u64,
        channel_id: Uuid,
        root_post_id: Uuid,
        message: String,
    },
    ListLoaded {
        generation: u64,
        request_id: u64,
        filter: ThreadsFilter,
        append: bool,
        response: Box<UserThreadsResponse>,
        users: Vec<User>,
    },
    ListLoadFailed {
        generation: u64,
        request_id: u64,
        message: String,
    },
    /// `(generation, localized_error_message)` for failed optimistic thread mutations.
    MutationFailed {
        generation: u64,
        message: String,
    },
}

/// Clipboard, attachment notice, and media preview result actions.
#[derive(Debug)]
pub(crate) enum MediaAction {
    ClipboardImageRead {
        target: ClipboardTarget,
        result: Result<Option<PendingAttachment>, String>,
    },
    Notice {
        is_error: bool,
        message: String,
    },
    PreviewLoaded {
        request_id: u64,
        content: MediaPreviewContent,
    },
    AdvancePreviewFrame,
}

/// Global search, saved/flagged posts, and bookmark mutation result actions.
#[derive(Debug)]
pub(crate) enum SearchAction {
    SearchLoaded {
        generation: u64,
        request_id: u64,
        page: u32,
        results: Box<PostSearchResults>,
        users: Vec<User>,
    },
    SearchFailed {
        generation: u64,
        request_id: u64,
        message: String,
    },
    FilesLoaded {
        generation: u64,
        request_id: u64,
        page: u32,
        results: Box<FileSearchResults>,
        users: Vec<User>,
    },
    FilesFailed {
        generation: u64,
        request_id: u64,
        message: String,
    },
    MentionsLoaded {
        generation: u64,
        request_id: u64,
        page: u32,
        results: Box<PostSearchResults>,
        users: Vec<User>,
    },
    MentionsFailed {
        generation: u64,
        request_id: u64,
        message: String,
    },
    FlaggedLoaded {
        generation: u64,
        request_id: u64,
        posts: PostList,
        users: Vec<User>,
        background: bool,
    },
    FlaggedFailed {
        generation: u64,
        request_id: u64,
        message: String,
        background: bool,
    },
    SetFlaggedSucceeded {
        generation: u64,
        request_id: u64,
        post_id: Uuid,
    },
    /// `(generation, request_id, post_id, localized_error_message)`.
    SetFlaggedFailed(u64, u64, Uuid, String),
}

/// Team user search, listing, and direct-message channel creation result actions.
#[derive(Debug)]
pub(crate) enum DmAction {
    TeamUsersLoaded {
        generation: u64,
        request_id: u64,
        users: Vec<User>,
    },
    UsersSearched {
        generation: u64,
        request_id: u64,
        query: String,
        users: Vec<User>,
        direct_command: bool,
        pending_message: Option<String>,
    },
    DirectChannelCreated {
        generation: u64,
        channel: Box<Channel>,
        pending_message: Option<String>,
    },
    GroupChannelsSearched {
        generation: u64,
        request_id: u64,
        channels: Vec<Channel>,
    },
    GroupChannelCreated {
        generation: u64,
        channel: Box<Channel>,
        pending_message: Option<String>,
    },
    ConversationVisibilityUpdated {
        generation: u64,
        visible: bool,
        label: Option<String>,
    },
    ConversationVisibilityFailed {
        generation: u64,
        channel_id: Uuid,
        visible: bool,
        message: String,
    },
    /// `(generation, request_id, localized_error_message)`.
    Failed(u64, Option<u64>, String),
}
