//! Value types, enums, and UI state containers shared across `state` submodules.

use std::fmt;

use kerm_chat_api::models::{
    channel::{Channel, ChannelType, ChannelUnreadSummary},
    post::PostList,
    thread::ThreadSummary,
    user::{PresenceState, User},
};
use kerm_tui::ThemePreset;
use ratatui::{layout::Rect, text::Line};
use uuid::Uuid;

use crate::attachments::RgbaFrame;

/// Maximum number of root posts kept in memory for the active channel buffer.
pub(crate) const MAX_CHANNEL_POSTS_BUFFER: usize = 500;

/// Page size requested when fetching initial or older channel posts.
pub(crate) const POSTS_PAGE_SIZE: u16 = 50;

/// Currently focused UI pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FocusPane {
    Composer,
    Sidebar,
    Messages,
    ThreadMessages,
    ThreadComposer,
}

/// Pre-resolved sidebar channel row.
#[derive(Debug, Clone)]
pub(crate) struct ChannelEntry {
    pub(crate) channel: Channel,
    pub(crate) unread: ChannelUnreadSummary,
    pub(crate) label: String,
    pub(crate) peer_status: Option<PresenceState>,
}

impl ChannelEntry {
    /// Returns a formatted target string (`#channel`, `🔒 channel`, or `@user`) for UI display.
    #[must_use]
    pub(crate) fn display_target(&self) -> String {
        match self.channel.kind {
            ChannelType::Public => format!("#{}", self.label),
            ChannelType::Private => format!("🔒 {}", self.label),
            ChannelType::Direct | ChannelType::Group => format!("@{}", self.label),
        }
    }
}

/// Collapsible sidebar section header metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SidebarHeader {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) collapsed: bool,
    pub(crate) item_count: usize,
    pub(crate) unread_mentions: u64,
    pub(crate) unread_count: usize,
}

/// Single visual row in the left sidebar.
#[derive(Debug, Clone)]
pub(crate) enum SidebarRow {
    Spacer,
    Header(SidebarHeader),
    Thread(Box<ThreadSummary>),
    Channel(Box<ChannelEntry>),
}

/// Asynchronous loading phase of the TUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoadStatus {
    LoadingWorkspace,
    LoadingMessages,
    Ready,
}

/// Active screen in the TUI.
#[derive(Debug, Clone)]
pub(crate) enum Screen {
    Onboarding(Box<OnboardingState>),
    Chat,
}

/// Interactive onboarding state when no valid token is configured yet.
#[derive(Clone)]
pub(crate) struct OnboardingState {
    pub(crate) token_input: String,
    pub(crate) save_token: bool,
    pub(crate) verifying: bool,
    pub(crate) error: Option<String>,
    pub(crate) env_path_display: String,
}

impl fmt::Debug for OnboardingState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OnboardingState")
            .field("token_input", &"[REDACTED]")
            .field("save_token", &self.save_token)
            .field("verifying", &self.verifying)
            .field("error", &self.error)
            .field("env_path_display", &self.env_path_display)
            .finish()
    }
}

impl OnboardingState {
    /// Creates an initial onboarding screen displaying the target `.env` path.
    #[must_use]
    pub(crate) const fn new(env_path_display: String, initial_error: Option<String>) -> Self {
        Self {
            token_input: String::new(),
            save_token: true,
            verifying: false,
            error: initial_error,
            env_path_display,
        }
    }
}

/// Loaded channel post page bundled for [`super::AppState::apply_post_list`].
#[derive(Debug)]
pub(crate) struct LoadedPostPage {
    pub(crate) channel_id: Uuid,
    pub(crate) request_id: u64,
    pub(crate) posts: PostList,
    pub(crate) users: Vec<User>,
    pub(crate) reset_scroll: bool,
}

/// Screen rectangles recorded during the latest render frame for mouse hit-testing.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct LayoutRegions {
    pub(crate) sidebar: Rect,
    pub(crate) sidebar_list: Rect,
    pub(crate) sidebar_offset: usize,
    pub(crate) messages: Rect,
    pub(crate) messages_stream: Rect,
    pub(crate) stream_top_line: u16,
    pub(crate) composer: Rect,
    pub(crate) thread_area: Rect,
    pub(crate) thread_stream: Rect,
    pub(crate) thread_stream_top_line: u16,
    pub(crate) thread_composer: Rect,
    pub(crate) thread_close_btn: Rect,
    pub(crate) narrow_thread_only: bool,
    pub(crate) overlay_modal: Rect,
    pub(crate) help_max_scroll: u16,
    pub(crate) modal_cancel_btn: Rect,
    pub(crate) modal_confirm_btn: Rect,
    pub(crate) switcher_list: Rect,
    pub(crate) switcher_offset: usize,
    pub(crate) theme_list: Rect,
    pub(crate) status_list: Rect,
    pub(crate) workspace_list: Rect,
    pub(crate) workspace_offset: usize,
    pub(crate) reaction_list: Rect,
    pub(crate) reaction_offset: usize,
    pub(crate) preview_image_area: Rect,
}

/// Visual line range (`start_line..end_line`) of a single rendered post in the wrapped stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PostSpan {
    pub(crate) post_id: Uuid,
    pub(crate) start_line: u16,
    pub(crate) end_line: u16,
}

/// Cached rendered message stream lines keyed by `(posts_revision, width, selection, focus)`.
#[derive(Debug, Default)]
pub(crate) struct MessageRenderCache {
    pub(crate) revision: u64,
    pub(crate) width: u16,
    pub(crate) selected_post_id: Option<Uuid>,
    pub(crate) messages_focused: bool,
    pub(crate) total_lines: u16,
    pub(crate) post_spans: Vec<PostSpan>,
    pub(crate) lines: Vec<Line<'static>>,
}

/// Visibility of the inline slash-command completion popup and ghost-text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum CompletionVisibility {
    #[default]
    Visible,
    Dismissed,
}

/// Active composer edit session targeting an existing own post.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EditingPost {
    pub(crate) post_id: Uuid,
    pub(crate) channel_id: Uuid,
    pub(crate) in_thread: bool,
}

/// Interactive confirmation state for deleting an own post (`d`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DeleteConfirmState {
    pub(crate) post_id: Uuid,
    pub(crate) channel_id: Uuid,
    pub(crate) preview: String,
}

/// Interactive filterable emoji reaction picker state (`r` on a selected message).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReactionPickerState {
    pub(crate) post_id: Uuid,
    pub(crate) query: String,
    pub(crate) selected: usize,
}

/// Source for an asynchronous in-TUI media preview load (`v`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PreviewSource {
    /// Authenticated kChat attachment (`GET /api/v4/files/:fileId`).
    Attachment {
        file_id: String,
        filename: String,
        is_text: bool,
        is_markdown: bool,
    },
    /// Unauthenticated external HTTPS image (e.g. `OpenGraph` thumbnail).
    ExternalImage { url: String },
}

/// Decoded content displayed inside the centered media preview modal (`v`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MediaPreviewContent {
    Loading,
    Image {
        frames: Vec<RgbaFrame>,
        frame_idx: usize,
        width: u32,
        height: u32,
    },
    Text {
        raw: String,
        scroll: u16,
        is_markdown: bool,
    },
    Error(String),
}

/// Active state of the in-TUI media preview modal (`v`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MediaPreviewState {
    pub(crate) request_id: u64,
    pub(crate) title: String,
    pub(crate) subtitle: String,
    pub(crate) content: MediaPreviewContent,
    pub(crate) open_file: Option<(String, String)>,
    pub(crate) open_url: Option<String>,
}

/// Active modal overlay rendered above the main chat workspace.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum Overlay {
    #[default]
    None,
    Help,
    QuickSwitcher(QuickSwitcherState),
    ThemePicker(ThemePickerState),
    StatusPicker(StatusPickerState),
    WorkspacePicker(WorkspacePickerState),
    DeleteConfirm(DeleteConfirmState),
    ReactionPicker(ReactionPickerState),
    MediaPreview(Box<MediaPreviewState>),
}

/// Interactive state for the `/ws` workspace modal picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WorkspacePickerState {
    pub(crate) selected: usize,
}

/// Interactive state for the `/status` presence modal picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StatusPickerState {
    pub(crate) selected: usize,
}

impl StatusPickerState {
    /// Opens the picker highlighting the user's current presence state.
    #[must_use]
    pub(crate) fn open(current: Option<&PresenceState>) -> Self {
        let selected = current
            .and_then(|cur| PresenceState::STANDARD.iter().position(|s| s == cur))
            .unwrap_or(0);
        Self { selected }
    }
}

/// Interactive state for the `/theme` modal picker with live preview and revert on cancel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ThemePickerState {
    pub(crate) original: ThemePreset,
    pub(crate) selected: usize,
}

impl ThemePickerState {
    /// Opens the picker highlighting `current` and remembering it for cancel/revert.
    #[must_use]
    pub(crate) fn open(current: ThemePreset) -> Self {
        let selected = ThemePreset::ALL
            .iter()
            .position(|preset| *preset == current)
            .unwrap_or(0);
        Self {
            original: current,
            selected,
        }
    }
}

/// Interactive state for the `Ctrl+K` quick channel/DM switcher modal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct QuickSwitcherState {
    pub(crate) query: String,
    pub(crate) selected: usize,
}

/// Visual severity of a dismissible chat banner toast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BannerKind {
    Info,
    Error,
}

/// Dismissible notification toast rendered above the composer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Banner {
    pub(crate) kind: BannerKind,
    pub(crate) text: String,
}

/// State machine for upward history pagination (`before` cursor) in the active channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum PaginationState {
    /// More older pages may exist and no fetch is currently in flight.
    HasMore,
    /// An older-posts page fetch is currently in flight.
    Loading,
    /// All available older posts (or the local buffer cap) have been reached.
    #[default]
    Exhausted,
}
