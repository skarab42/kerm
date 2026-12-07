//! TEA actions, declarative effects, and top-level reducer dispatch.

mod commands;
mod input;
mod media;
mod mouse;
mod overlays;
mod reactions;
mod realtime;
#[cfg(test)]
mod tests;
mod thread;
mod workspace;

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
    loader::ChannelsRefreshSnapshot,
    state::{AppState, LoadedPostPage, LoadedThreadPage, MediaPreviewContent, PreviewSource},
};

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

/// Input events processed by [`reduce`].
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

/// Side effects requested by [`reduce`] and executed by the async runtime.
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
    LoadChannelPosts {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        request_id: u64,
        reset_scroll: bool,
    },
    LoadOlderPosts {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        before: Uuid,
        request_id: u64,
    },
    SendMessage {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        message: String,
    },
    SendMessageWithAttachments {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        root_post_id: Option<Uuid>,
        message: String,
        attachments: Vec<PendingAttachment>,
    },
    ReadClipboardImage {
        in_thread: bool,
    },
    DownloadAttachment {
        generation: u64,
        subdomain: Subdomain,
        file_id: String,
        filename: String,
        open_after: bool,
    },
    OpenUrl(String),
    LoadMediaPreview {
        generation: u64,
        request_id: u64,
        subdomain: Subdomain,
        source: PreviewSource,
    },
    LoadPostThread {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        root_post_id: Uuid,
        from_post: Option<Uuid>,
        request_id: u64,
    },
    SendThreadReply {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        root_post_id: Uuid,
        message: String,
    },
    MarkThreadRead {
        subdomain: Subdomain,
        team_id: Uuid,
        thread_id: Uuid,
        timestamp_ms: u64,
    },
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
    AddReaction {
        generation: u64,
        subdomain: Subdomain,
        user_id: Uuid,
        post_id: Uuid,
        emoji_name: String,
    },
    RemoveReaction {
        generation: u64,
        subdomain: Subdomain,
        user_id: Uuid,
        post_id: Uuid,
        emoji_name: String,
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

/// Pure TEA reducer: updates [`AppState`] and returns declarative [`Effect`]s.
pub(crate) fn reduce(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::Key(key) => input::handle_key(state, key),
        Action::Mouse(mouse) => mouse::handle_mouse(state, mouse),
        Action::Paste(text) => input::handle_paste(state, &text),
        Action::WorkspaceLoaded {
            generation,
            snapshot,
        } => workspace::apply_workspace(state, generation, *snapshot),
        Action::PostSent(post) => {
            state.upsert_post(*post);
            workspace::maybe_emit_read_receipt(state)
        }
        Action::ChannelsRefreshed {
            generation,
            snapshot,
        } => workspace::apply_channels_refresh(state, generation, *snapshot),
        Action::StatusesRefreshed {
            generation,
            statuses,
        } => workspace::apply_statuses_refresh(state, generation, statuses),
        Action::StatusUpdated { generation, status } => {
            workspace::apply_status_updated(state, generation, status)
        }
        Action::CustomStatusUpdated { generation, status } => {
            workspace::apply_custom_status_updated(state, generation, status)
        }
        Action::MarkViewedFailed {
            channel_id,
            post_id,
        } => {
            state.rollback_read_receipt(channel_id, post_id);
            Vec::new()
        }
        Action::Realtime { generation, event } => {
            realtime::handle_realtime(state, generation, event)
        }
        Action::Tick => handle_tick(state),
        other => reduce_async_result(state, other),
    }
}

fn handle_tick(state: &mut AppState) -> Vec<Effect> {
    state.prune_expired_typing();
    if state.is_loading() || state.is_thread_loading() || state.needs_tick() {
        state.spinner_frame = state.spinner_frame.wrapping_add(1);
    }
    if let crate::state::Overlay::MediaPreview(preview) = &mut state.overlay
        && let MediaPreviewContent::Image {
            frames, frame_idx, ..
        } = &mut preview.content
        && frames.len() > 1
    {
        *frame_idx = (*frame_idx + 1) % frames.len();
    }
    Vec::new()
}

fn reduce_async_result(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::ChannelPostsLoaded {
            channel_id,
            request_id,
            posts,
            users,
            reset_scroll,
        } => {
            state.apply_post_list(LoadedPostPage {
                channel_id,
                request_id,
                posts,
                users,
                reset_scroll,
            });
            workspace::maybe_emit_read_receipt(state)
        }
        Action::OlderPostsLoaded {
            channel_id,
            request_id,
            posts,
            users,
        } => {
            state.prepend_older_posts(LoadedPostPage {
                channel_id,
                request_id,
                posts,
                users,
                reset_scroll: false,
            });
            Vec::new()
        }
        Action::OlderPostsFailed {
            channel_id,
            request_id,
            message,
        } => workspace::handle_older_posts_failed(state, channel_id, request_id, message),
        other => reduce_error_result(state, other),
    }
}

fn reduce_error_result(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::ThreadLoadFailed {
            generation,
            channel_id,
            root_post_id,
            request_id,
            is_older_page,
            message,
        } => reduce_thread_load_failed(
            state,
            thread::ThreadLoadFailure {
                generation,
                channel_id,
                root_post_id,
                request_id,
                is_older_page,
                message,
            },
        ),
        Action::AuthFailed {
            generation,
            reason,
            env_path_display,
        } => workspace::handle_auth_failed(state, generation, reason, env_path_display),
        Action::ApiError {
            generation,
            channel_id,
            request_id,
            message,
        } => workspace::handle_api_error(state, generation, channel_id, request_id, message),
        other => reduce_post_mutation(state, other),
    }
}

fn reduce_thread_load_failed(
    state: &mut AppState,
    failure: thread::ThreadLoadFailure,
) -> Vec<Effect> {
    thread::handle_thread_load_failed(state, failure);
    Vec::new()
}

fn reduce_post_mutation(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::ThreadLoaded(page) => return thread::handle_thread_loaded(state, *page),
        Action::ThreadReplySent { generation, post } => {
            return thread::handle_thread_reply_sent(state, generation, *post);
        }
        Action::PostUpdated(post) => {
            state.upsert_post(*post);
            state.set_info(rust_i18n::t!("messages.edit_saved").into_owned());
        }
        Action::PostDeleted {
            channel_id,
            post_id,
        } => {
            if state.active_channel_id == Some(channel_id) {
                state.remove_post_by_id(post_id);
            }
            state.set_info(rust_i18n::t!("messages.deleted").into_owned());
        }
        Action::ReactionAdded(reaction) => state.apply_reaction_added(&reaction),
        Action::ReactionRemoved {
            post_id,
            user_id,
            emoji_name,
        } => state.apply_reaction_removed(post_id, user_id, &emoji_name),
        Action::ClipboardImageRead { in_thread, result } => {
            return commands::handle_clipboard_image_read(state, in_thread, result);
        }
        Action::MediaNotice { is_error, message } => {
            if is_error {
                state.set_error(message);
            } else {
                state.set_info(message);
            }
        }
        Action::MediaPreviewLoaded {
            request_id,
            content,
        } => {
            if let crate::state::Overlay::MediaPreview(preview) = &mut state.overlay
                && preview.request_id == request_id
            {
                preview.content = content;
            }
        }
        _ => {}
    }
    Vec::new()
}
