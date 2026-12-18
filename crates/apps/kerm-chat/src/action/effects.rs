//! Declarative TEA effect and parameter type definitions.

use kerm_chat_api::{
    BearerToken, Subdomain,
    models::user::{CustomStatus, PresenceState},
};
use kerm_chat_core::{
    config::NotificationConfig,
    loader::SendAttachmentsParams,
    params::{
        CategoryMuteParams, ChannelMuteParams, CreateDirectChannelParams, DeleteDraftParams,
        DownloadAttachmentParams, FlaggedPostsParams, MarkThreadReadParams, MarkThreadUnreadParams,
        NewerPostsParams, OlderPostsParams, PostLoadParams, ReactionParams, SearchPostsParams,
        SearchUsersParams, SetPostFlaggedParams, SetThreadFollowingParams, ThreadLoadParams,
        ThreadReplyParams, ThreadsListLoadParams, UpsertDraftParams,
    },
};
use kerm_chat_rt::WorkspaceSubscription;
use kerm_core::{AuthBackend, ReleaseInfo, UpdateCheckFrequency};
use kerm_tui::{KeymapPreset, ThemePalette};
use uuid::Uuid;

use super::{drafts::DraftClearPolicy, meet::MeetEffect, types::ClipboardTarget};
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
    Logout {
        generation: u64,
    },
    WatchChannel {
        subdomain: Subdomain,
        channel_id: Uuid,
    },
    SendTyping {
        channel_id: Uuid,
        user_id: Uuid,
    },
    SwitchWorkspace {
        subdomain: Subdomain,
        request_id: u64,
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
    SaveCollapsedSections(Vec<String>),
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
    LoadOlderPosts(OlderPostsParams),
    LoadNewerPosts(NewerPostsParams),
    LoadPostThread(ThreadLoadParams),
    LoadPostForJump {
        generation: u64,
        subdomain: Subdomain,
        post_id: Uuid,
    },
    LoadThreadsList(ThreadsListLoadParams),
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
    SearchPosts(SearchPostsParams),
    LoadFlaggedPosts(FlaggedPostsParams),
    ListTeamUsers {
        generation: u64,
        subdomain: Subdomain,
        team_id: Uuid,
        request_id: u64,
    },
    SearchUsers(SearchUsersParams),
    CreateDirectChannel(CreateDirectChannelParams),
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
    UpdateChannelMute(ChannelMuteParams),
    UpdateCategoryMute(CategoryMuteParams),
    UpsertDraft(UpsertDraftParams),
    DeleteDraft(DeleteDraftParams),
    SetPostFlagged(SetPostFlaggedParams),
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
    CopyToClipboard(String),
    DownloadAttachment(DownloadAttachmentParams),
    OpenUrl(String),
    LoadPreview {
        generation: u64,
        request_id: u64,
        subdomain: Subdomain,
        source: PreviewSource,
    },
}
