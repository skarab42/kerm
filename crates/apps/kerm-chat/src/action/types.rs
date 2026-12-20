//! TEA action and workspace snapshot type definitions.

use std::collections::HashMap;

use crossterm::event::{KeyEvent, MouseEvent};
use kerm_chat_api::{
    ReminderTarget, Subdomain,
    models::{
        channel::{Channel, ChannelCategory, UpdateChannelNotifyPropsRequest},
        command::CommandResponse,
        post::{Post, PostList, Reaction},
        thread::UserThreadsResponse,
        user::{CustomStatus, PresenceState, User, UserStatus},
    },
};
use kerm_chat_core::{
    attachments::PendingAttachment,
    loader::{ChannelsRefreshSnapshot, LoadError, LoadedReminders},
};
use kerm_chat_rt::RealtimeEvent;
use kerm_core::UpdateEvent;
use uuid::Uuid;

use super::{
    drafts::{DraftClearPolicy, DraftDeleteFailure},
    params::ChannelNotifyOrigin,
};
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
pub(crate) use kerm_chat_core::model::WorkspaceSnapshot;
/// Outcome of one provisional workspace request.
#[derive(Debug)]
pub(crate) struct WorkspaceSwitchOutcome {
    pub(crate) request_id: u64,
    pub(crate) result: Result<Box<WorkspaceSnapshot>, LoadError>,
    pub(crate) env_path_display: String,
}

/// Input events processed by [`super::reduce`].
#[derive(Debug)]
pub(crate) enum Action {
    Key(KeyEvent),
    Mouse(MouseEvent),
    Paste(String),
    FocusChanged(bool),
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
    Meet(super::meet::MeetAction),
    Scheduled(super::scheduled::ScheduledAction),
}

/// Workspace, session, presence, and top-level API/auth result actions.
#[derive(Debug)]
pub(crate) enum WorkspaceAction {
    Loaded {
        generation: u64,
        snapshot: Box<WorkspaceSnapshot>,
    },
    SwitchCompleted(WorkspaceSwitchOutcome),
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
    ChannelNotifyPropsUpdated {
        generation: u64,
        request: UpdateChannelNotifyPropsRequest,
        origin: ChannelNotifyOrigin,
    },
    ChannelNotifyPropsFailed {
        generation: u64,
        channel_id: Uuid,
        message: String,
    },
    CategoryMuteUpdated {
        generation: u64,
        category: ChannelCategory,
    },
    CommandExecuted {
        generation: u64,
        channel_id: Uuid,
        root_id: Option<Uuid>,
        command_name: String,
        response: Box<CommandResponse>,
    },
    CommandFailed {
        generation: u64,
        command_name: String,
        not_found: bool,
        message: String,
    },
    MarkViewedFailed {
        channel_id: Uuid,
        post_id: Uuid,
    },
    AuthFailed {
        generation: u64,
        reason: String,
        env_path_display: String,
    },
    LoggedOut {
        generation: u64,
        message: String,
        is_error: bool,
        env_path_display: String,
    },
    ApiError {
        generation: u64,
        channel_id: Option<Uuid>,
        request_id: Option<u64>,
        message: String,
    },
    KeymapsReloaded(kerm_tui::KeymapRegistry),
    KeymapFileResult(kerm_tui::KeymapFileOutcome),
    ThemesReloaded(kerm_tui::ThemeRegistry),
    ThemeFileResult(kerm_tui::ThemeFileOutcome),
    Update(UpdateEvent),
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
        posts: PostList,
        users: Vec<User>,
    },
    SearchFailed {
        generation: u64,
        request_id: u64,
        message: String,
    },
    FlaggedLoaded {
        generation: u64,
        request_id: u64,
        posts: PostList,
        users: Vec<User>,
    },
    FlaggedFailed {
        generation: u64,
        request_id: u64,
        message: String,
    },
    SetFlaggedFailed {
        generation: u64,
        request_id: u64,
        post_id: Uuid,
        attempted_flagged: bool,
        message: String,
    },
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
    /// `(generation, request_id, localized_error_message)`.
    Failed(u64, Option<u64>, String),
}
