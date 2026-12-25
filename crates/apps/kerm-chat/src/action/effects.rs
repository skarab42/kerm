//! Declarative TEA effect and parameter type definitions.

use kerm_chat_api::{
    BearerToken, Subdomain,
    models::{
        channel::{Channel, CreateChannelRequest, PatchChannelRequest},
        user::{CustomStatus, PresenceState},
    },
};
use kerm_chat_core::{
    attachments::PendingAttachment, channel_lifecycle::ChannelEditField, config::NotificationConfig,
};
use kerm_chat_rt::WorkspaceSubscription;
use kerm_core::{AuthBackend, ReleaseInfo, UpdateCheckFrequency};
use kerm_tui::{KeymapPreset, ThemePalette};
use uuid::Uuid;

use super::{
    drafts::DraftClearPolicy,
    meet::MeetEffect,
    params::{
        BrowseChannelsParams, CategoriesUpdateParams, CategoryOrderUpdateParams,
        CategoryUpdateParams, ChannelNotifyPropsParams, CopyKind, CreateCategoryParams,
        CreateDirectChannelParams, CreateScheduledPostParams, DeleteCategoryParams,
        DeleteDraftParams, DeleteReminderParams, DeleteScheduledPostParams,
        DownloadAttachmentParams, ExecuteCommandParams, FlaggedPostsParams, LoadPinnedPostsParams,
        LoadRemindersParams, MarkAllReadParams, MarkChannelsReadParams, MarkPostUnreadParams,
        MarkThreadReadParams, MarkThreadUnreadParams, NewerPostsParams, OlderPostsParams,
        PostLoadParams, ReactionParams, SearchMentionUsersParams, SearchPostsParams,
        SearchUsersParams, SendScheduledNowParams, SetPostFlaggedParams, SetPostPinnedParams,
        SetPostReminderParams, SetShowUnreadSectionParams, SetThreadFollowingParams,
        SwitcherChannelsParams, ThreadLoadParams, ThreadReplyParams, ThreadsListLoadParams,
        UpdateScheduledPostParams, UpsertDraftParams,
    },
    types::ClipboardTarget,
};
use crate::state::PreviewSource;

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
    pub(crate) attachments: Vec<PendingAttachment>,
    /// Draft-clear policy captured at submission time.
    pub(crate) draft_policy: DraftClearPolicy,
}

/// Side effects requested by [`super::reduce`] and executed by the async runtime.
#[derive(Debug, PartialEq)]
pub(crate) enum Effect {
    Session(SessionEffect),
    Query(QueryEffect),
    Post(PostEffect),
    Status(StatusEffect),
    Media(MediaEffect),
    Meet(MeetEffect),
}

/// Session lifecycle, realtime subscription, and local preference persistence effects.
#[derive(Debug, PartialEq)]
pub(crate) enum SessionEffect {
    ConnectWithToken {
        token: BearerToken,
        save_backend: Option<AuthBackend>,
        generation: u64,
    },
    StartRealtime {
        generation: u64,
        subscription: WorkspaceSubscription,
    },
    StopRealtime,
    WakeRealtime,
    Logout {
        generation: u64,
    },
    WatchChannel {
        subdomain: Subdomain,
        channel_id: Uuid,
    },
    SendTyping {
        channel_id: Uuid,
        parent_id: Option<Uuid>,
        user_id: Uuid,
    },
    SwitchWorkspace {
        subdomain: Subdomain,
        request_id: u64,
    },
    JoinChannel {
        generation: u64,
        subdomain: Subdomain,
        channel: Box<Channel>,
        user_id: Uuid,
        open_after_join: bool,
    },
    CreateChannel {
        generation: u64,
        subdomain: Subdomain,
        request: Box<CreateChannelRequest>,
    },
    PatchChannel {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        field: ChannelEditField,
        request: Box<PatchChannelRequest>,
    },
    SaveWorkspacePreference(Subdomain),
    SaveTheme(String),
    CreateTheme {
        name: String,
        source: ThemePalette,
    },
    EditTheme {
        name: String,
    },
    ReloadThemes,
    SaveKeymap(String),
    CreateKeymap {
        name: String,
        base: KeymapPreset,
        source_overrides: Option<kerm_tui::KeymapFile>,
    },
    EditKeymap {
        name: String,
    },
    UpdateKeymap {
        name: String,
    },
    ReloadKeymaps,
    SetMouseCapture(bool),
    SaveCommandHistory(Vec<String>),
    SaveNotifications(NotificationConfig),
    SaveUpdateCheck(UpdateCheckFrequency),
    CheckForUpdate,
    InstallUpdate(Box<ReleaseInfo>),
    Notify {
        title: String,
        body: String,
        desktop: bool,
        bell: bool,
    },
    SetWindowTitle(String),
    Redraw,
}

/// Asynchronous read/query effects against the chat API.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum QueryEffect {
    LoadChannelPosts(PostLoadParams),
    LoadChannelStats {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        broadcast_check_request_id: Option<u64>,
    },
    LoadOlderPosts(OlderPostsParams),
    LoadNewerPosts(NewerPostsParams),
    LoadPostThread(ThreadLoadParams),
    LoadPostForJump {
        generation: u64,
        subdomain: Subdomain,
        post_id: Uuid,
    },
    LoadThreadsList(ThreadsListLoadParams),
    LoadScheduledPosts {
        generation: u64,
        request_id: u64,
        subdomain: Subdomain,
        team_id: Uuid,
    },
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
    RefreshMe {
        generation: u64,
        subdomain: Subdomain,
    },
    RefreshUsers {
        generation: u64,
        subdomain: Subdomain,
        user_ids: Vec<Uuid>,
    },
    RefreshCustomEmojis {
        generation: u64,
        subdomain: Subdomain,
    },
    RefreshDeletedPosts {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        since_ms: u64,
    },
    RefreshDrafts {
        generation: u64,
        subdomain: Subdomain,
        team_id: Uuid,
    },
    RefreshServers {
        generation: u64,
    },
    RefreshConferences {
        generation: u64,
        subdomain: Subdomain,
    },
    SearchPosts(SearchPostsParams),
    SearchFiles(SearchPostsParams),
    SearchMentions(SearchPostsParams),
    LoadFlaggedPosts(FlaggedPostsParams),
    LoadPinnedPosts(LoadPinnedPostsParams),
    LoadReminders(LoadRemindersParams),
    ListTeamUsers {
        generation: u64,
        subdomain: Subdomain,
        team_id: Uuid,
        request_id: u64,
    },
    SearchUsers(SearchUsersParams),
    SearchMentionUsers(SearchMentionUsersParams),
    CancelMentionSearch,
    CreateDirectChannel(CreateDirectChannelParams),
    BrowseChannels(BrowseChannelsParams),
    CancelBrowseChannels,
    LoadSwitcherPublicChannels(SwitcherChannelsParams),
    CancelSwitcherChannelSearch,
}

/// Post, thread, reaction, and read-receipt mutation effects.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PostEffect {
    SendMessage {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        message: String,
        draft_policy: DraftClearPolicy,
    },
    SendMessageWithAttachments(SendAttachmentsParams),
    SendThreadReply(ThreadReplyParams),
    MarkThreadRead(MarkThreadReadParams),
    MarkAllThreadsRead {
        generation: u64,
        subdomain: Subdomain,
        team_id: Uuid,
    },
    MarkThreadUnread(MarkThreadUnreadParams),
    SetThreadFollowing(SetThreadFollowingParams),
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
    MarkChannelViewed {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        post_id: Uuid,
    },
    MarkAllRead(MarkAllReadParams),
    MarkChannelsRead(MarkChannelsReadParams),
    MarkPostUnread(MarkPostUnreadParams),
    UpdateChannelNotifyProps(ChannelNotifyPropsParams),
    CreateCategory(CreateCategoryParams),
    DeleteCategory(DeleteCategoryParams),
    UpdateCategory(CategoryUpdateParams),
    UpdateCategories(CategoriesUpdateParams),
    UpdateCategoryOrder(CategoryOrderUpdateParams),
    SetShowUnreadSection(SetShowUnreadSectionParams),
    UpsertDraft(UpsertDraftParams),
    DeleteDraft(DeleteDraftParams),
    CreateScheduledPost(Box<CreateScheduledPostParams>),
    UpdateScheduledPost(Box<UpdateScheduledPostParams>),
    DeleteScheduledPost(DeleteScheduledPostParams),
    SendScheduledNow(Box<SendScheduledNowParams>),
    SetPostFlagged(SetPostFlaggedParams),
    SetPostPinned(SetPostPinnedParams),
    SetPostReminder(SetPostReminderParams),
    DeleteReminder(DeleteReminderParams),
    ExecuteCommand(ExecuteCommandParams),
}

/// User presence and custom status mutation effects.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum StatusEffect {
    Update {
        generation: u64,
        subdomain: Subdomain,
        user_id: Uuid,
        status: PresenceState,
    },
    SetCustom {
        generation: u64,
        subdomain: Subdomain,
        status: CustomStatus,
    },
    ClearCustom {
        generation: u64,
        subdomain: Subdomain,
    },
}

/// Media preview, attachment download, clipboard, and external URL effects.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum MediaEffect {
    ReadClipboardImage(ClipboardTarget),
    CopyToClipboard {
        text: String,
        kind: CopyKind,
    },
    DownloadAttachment(DownloadAttachmentParams),
    OpenUrl(String),
    LoadPreview {
        generation: u64,
        request_id: u64,
        subdomain: Subdomain,
        source: PreviewSource,
    },
}
