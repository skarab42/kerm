//! Declarative TEA effect and parameter type definitions.

use kerm_chat_api::{
    BearerToken, Subdomain,
    models::{
        channel::{Channel, ChannelType, CreateChannelRequest, PatchChannelRequest},
        post::PostPriority,
        user::{CustomStatus, PresenceState},
    },
};
use kerm_chat_core::{channel_lifecycle::ChannelEditField, config::NotificationConfig};
use kerm_chat_rt::WorkspaceSubscription;
use kerm_core::{AuthBackend, ReleaseInfo, UpdateCheckFrequency};
use kerm_tui::{KeymapPreset, ThemePalette};
use uuid::Uuid;

use super::{drafts::DraftClearPolicy, meet::MeetEffect, params, types::ClipboardTarget};
use crate::state::PreviewSource;

/// Side effects requested by [`super::reduce`] and executed by the async runtime.
#[derive(Debug, PartialEq)]
pub(crate) enum Effect {
    Session(SessionEffect),
    Query(QueryEffect),
    Post(PostEffect),
    Status(StatusEffect),
    Media(MediaEffect),
    Meet(MeetEffect),
    ChannelInfo(super::channel_info::ChannelInfoEffect),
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
    ArchiveChannel {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        channel_name: String,
    },
    RestoreChannel {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        channel_name: String,
    },
    UpdateChannelPrivacy {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        target_privacy: ChannelType,
    },
    SaveWorkspacePreference(Subdomain),
    SaveTheme {
        name: String,
        auto: bool,
    },
    SaveThemeAuto(bool),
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
    LoadChannelPosts(params::PostLoadParams),
    LoadChannelStats {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        broadcast_check_request_id: Option<u64>,
    },
    LoadOlderPosts(params::OlderPostsParams),
    LoadNewerPosts(params::NewerPostsParams),
    LoadPostThread(params::ThreadLoadParams),
    LoadPostForJump {
        generation: u64,
        subdomain: Subdomain,
        post_id: Uuid,
    },
    LoadThreadsList(params::ThreadsListLoadParams),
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
    SearchPosts(params::SearchPostsParams),
    SearchFiles(params::SearchPostsParams),
    SearchMentions(params::SearchPostsParams),
    LoadFlaggedPosts(params::FlaggedPostsParams),
    LoadPinnedPosts(params::LoadPinnedPostsParams),
    LoadPostEditHistory(params::LoadPostEditHistoryParams),
    LoadReminders(params::LoadRemindersParams),
    ListTeamUsers {
        generation: u64,
        subdomain: Subdomain,
        team_id: Uuid,
        request_id: u64,
    },
    SearchUsers(params::SearchUsersParams),
    SearchGroupChannels(params::SearchGroupChannelsParams),
    SearchMentionUsers(params::SearchMentionUsersParams),
    CancelMentionSearch,
    CreateDirectChannel(params::CreateDirectChannelParams),
    CreateGroupChannel(params::CreateGroupChannelParams),
    ConvertGroupMessage(params::ConvertGroupMessageParams),
    SetConversationVisibility(params::SetConversationVisibilityParams),
    BrowseChannels(params::BrowseChannelsParams),
    CancelBrowseChannels,
    LoadSwitcherPublicChannels(params::SwitcherChannelsParams),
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
        priority: Option<PostPriority>,
        draft_policy: DraftClearPolicy,
    },
    SendMessageWithAttachments(params::SendAttachmentsParams),
    SendThreadReply(params::ThreadReplyParams),
    MarkThreadRead(params::MarkThreadReadParams),
    MarkAllThreadsRead {
        generation: u64,
        subdomain: Subdomain,
        team_id: Uuid,
    },
    MarkThreadUnread(params::MarkThreadUnreadParams),
    SetThreadFollowing(params::SetThreadFollowingParams),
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
    AddReaction(params::ReactionParams),
    RemoveReaction(params::ReactionParams),
    MarkChannelViewed {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        post_id: Uuid,
    },
    MarkAllRead(params::MarkAllReadParams),
    MarkChannelsRead(params::MarkChannelsReadParams),
    MarkPostUnread(params::MarkPostUnreadParams),
    UpdateChannelNotifyProps(params::ChannelNotifyPropsParams),
    CreateCategory(params::CreateCategoryParams),
    DeleteCategory(params::DeleteCategoryParams),
    UpdateCategory(params::CategoryUpdateParams),
    UpdateCategories(params::CategoriesUpdateParams),
    UpdateCategoryOrder(params::CategoryOrderUpdateParams),
    SetShowUnreadSection(params::SetShowUnreadSectionParams),
    SetCollapsePreviews(params::SetCollapsePreviewsParams),
    UpsertDraft(params::UpsertDraftParams),
    DeleteDraft(params::DeleteDraftParams),
    CreateScheduledPost(Box<params::CreateScheduledPostParams>),
    UpdateScheduledPost(Box<params::UpdateScheduledPostParams>),
    DeleteScheduledPost(params::DeleteScheduledPostParams),
    SendScheduledNow(Box<params::SendScheduledNowParams>),
    SetPostFlagged(params::SetPostFlaggedParams),
    SetPostPinned(params::SetPostPinnedParams),
    SetPostAcknowledgement(params::SetPostAcknowledgementParams),
    SetPostReminder(params::SetPostReminderParams),
    DeleteReminder(params::DeleteReminderParams),
    ForwardPost(params::ForwardPostParams),
    MoveThread(params::MoveThreadParams),
    RestorePostVersion(params::RestorePostVersionParams),
    ExecuteCommand(params::ExecuteCommandParams),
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
        kind: params::CopyKind,
    },
    DownloadAttachment(params::DownloadAttachmentParams),
    OpenUrl(String),
    LoadPreview {
        generation: u64,
        request_id: u64,
        subdomain: Subdomain,
        has_image_proxy: bool,
        source: PreviewSource,
    },
    LoadInlineImage {
        generation: u64,
        subdomain: Subdomain,
        has_image_proxy: bool,
        url: String,
    },
}
