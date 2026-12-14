//! Value types, enums, and UI state containers shared across `state` submodules.

use std::fmt;

use kerm_chat_api::models::{
    channel::{Channel, ChannelType, ChannelUnreadSummary},
    post::PostList,
    thread::ThreadSummary,
    user::{PresenceState, User},
};
use ratatui::{layout::Rect, text::Line};
use uuid::Uuid;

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

/// Terminal mouse capture state controlled via `/mouse [on|off]` and `[ui] mouse`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum MouseCapture {
    #[default]
    Enabled,
    Disabled,
}

impl MouseCapture {
    #[must_use]
    pub(crate) const fn from_bool(enabled: bool) -> Self {
        if enabled {
            Self::Enabled
        } else {
            Self::Disabled
        }
    }

    #[must_use]
    pub(crate) const fn is_enabled(self) -> bool {
        matches!(self, Self::Enabled)
    }
}

/// Sidebar display state for the `MUTED` channels section.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum MutedVisibility {
    /// Shown collapsed at the bottom of the sidebar (startup default).
    #[default]
    Collapsed,
    /// Expanded by the user for the current session.
    Expanded,
    /// Omitted from the sidebar (`[chat] hide_muted = true` in `config.toml`).
    Hidden,
}

impl MutedVisibility {
    /// Updates collapse state unless hidden, returning `true` if the state changed.
    pub(crate) const fn set_collapsed(&mut self, collapsed: bool) -> bool {
        let next = if collapsed {
            Self::Collapsed
        } else {
            Self::Expanded
        };
        if matches!(*self, Self::Hidden)
            || matches!(
                (*self, next),
                (Self::Collapsed, Self::Collapsed) | (Self::Expanded, Self::Expanded)
            )
        {
            false
        } else {
            *self = next;
            true
        }
    }
}

/// Returns the visual prefix glyph (`#`, `🔒`, or `@`) for a channel kind.
#[must_use]
pub(crate) const fn channel_kind_glyph(kind: ChannelType) -> &'static str {
    match kind {
        ChannelType::Public => "#",
        ChannelType::Private => "🔒",
        ChannelType::Direct | ChannelType::Group => "@",
    }
}

/// Pre-resolved sidebar channel row.
#[derive(Debug, Clone)]
pub(crate) struct ChannelEntry {
    pub(crate) channel: Channel,
    pub(crate) unread: ChannelUnreadSummary,
    pub(crate) label: String,
    pub(crate) peer_status: Option<PresenceState>,
    pub(crate) muted: bool,
}

impl ChannelEntry {
    /// Returns a formatted target string (`#channel`, `🔒 channel`, or `@user`) for UI display.
    #[must_use]
    pub(crate) fn display_target(&self) -> String {
        let glyph = channel_kind_glyph(self.channel.kind);
        if self.channel.kind == ChannelType::Private {
            format!("{glyph} {}", self.label)
        } else {
            format!("{glyph}{}", self.label)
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
    Draft(Box<super::DraftEntry>),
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

/// Status feedback displayed below the onboarding form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OnboardingFeedback {
    /// Informational notice (e.g. post-logout confirmation).
    Info(String),
    /// Actionable error message (e.g. invalid token or auth failure).
    Error(String),
}

/// Interactive onboarding state when no valid token is configured yet.
#[derive(Clone)]
pub(crate) struct OnboardingState {
    pub(crate) token_input: String,
    pub(crate) save_token: bool,
    pub(crate) verifying: bool,
    pub(crate) feedback: Option<OnboardingFeedback>,
    pub(crate) env_path_display: String,
}

impl fmt::Debug for OnboardingState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OnboardingState")
            .field("token_input", &"[REDACTED]")
            .field("save_token", &self.save_token)
            .field("verifying", &self.verifying)
            .field("feedback", &self.feedback)
            .field("env_path_display", &self.env_path_display)
            .finish()
    }
}

impl OnboardingState {
    /// Creates an initial onboarding screen displaying the target storage destination.
    #[must_use]
    pub(crate) fn new(env_path_display: String, initial_error: Option<String>) -> Self {
        Self {
            token_input: String::new(),
            save_token: true,
            verifying: false,
            feedback: initial_error.map(OnboardingFeedback::Error),
            env_path_display,
        }
    }

    /// Creates an onboarding screen with an informational notice (e.g. post-logout confirmation).
    #[must_use]
    pub(crate) fn with_notice(env_path_display: String, notice: String) -> Self {
        let mut state = Self::new(env_path_display, None);
        state.feedback = Some(OnboardingFeedback::Info(notice));
        state
    }

    /// Clears any displayed error or informational feedback banner.
    pub(crate) fn clear_feedback(&mut self) {
        self.feedback = None;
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
    pub(crate) is_around: bool,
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
    pub(crate) overlay_list: Rect,
    pub(crate) overlay_list_offset: usize,
    pub(crate) overlay_max_scroll: u16,
    pub(crate) modal_cancel_btn: Rect,
    pub(crate) modal_confirm_btn: Rect,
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
    /// Cumulative wrapped-row offsets (`offsets[i]` = wrapped rows before logical line `i`).
    pub(crate) line_offsets: Vec<u32>,
    pub(crate) post_spans: Vec<PostSpan>,
    pub(crate) lines: Vec<Line<'static>>,
}

pub(crate) use kerm_tui::CompletionVisibility;

/// Active composer edit session targeting an existing own post.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EditingPost {
    pub(crate) post_id: Uuid,
    pub(crate) channel_id: Uuid,
    pub(crate) in_thread: bool,
}

pub(crate) use kerm_tui::BannerKind;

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

/// Mutable sidebar target resolved from the currently highlighted sidebar row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SidebarMuteTarget {
    Channel { id: Uuid, muted: bool },
    Category { id: String, muted: bool },
}

/// Synchronization state between initial HTTP snapshots and the Pusher real-time stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum RealtimeSyncState {
    /// No initial catch-up or post-disconnect resync is pending.
    #[default]
    Synced,
    /// Waiting for the first workspace subscription in this generation to catch up active posts.
    PendingInitialCatchup,
    /// Reconnecting after an interruption; a full resync is required on the next `Connected`.
    PendingReconnectResync,
}
