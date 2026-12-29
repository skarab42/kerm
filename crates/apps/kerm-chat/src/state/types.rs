//! TUI-specific value types paired with UI-agnostic domain types re-exported from
//! [`kerm_chat_core::domain`] and [`kerm_chat_core::model`].

use std::collections::HashSet;

pub(crate) use kerm_chat_core::{
    domain::{
        ChannelEntry, EditingPost, LoadStatus, LoadedPostPage, MutedVisibility, PaginationState,
        SidebarHeader, SidebarMuteTarget, SidebarRow, SidebarSectionTitle, channel_kind_glyph,
    },
    model::MAX_CHANNEL_POSTS_BUFFER,
    realtime::RealtimeSyncState,
};
pub(crate) use kerm_tui::{BannerKind, CompletionVisibility};
use ratatui::layout::Rect;
use uuid::Uuid;

/// Currently focused UI pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FocusPane {
    Composer,
    Sidebar,
    Messages,
    ThreadsList,
    DraftsList,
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
    pub(crate) threads_list: Rect,
    pub(crate) threads_tab_all: Rect,
    pub(crate) threads_tab_unread: Rect,
    pub(crate) threads_list_offset: usize,
    pub(crate) drafts_list: Rect,
    pub(crate) drafts_tab_drafts: Rect,
    pub(crate) drafts_tab_scheduled: Rect,
    pub(crate) drafts_list_offset: usize,
    pub(crate) overlay_modal: Rect,
    pub(crate) overlay_list: Rect,
    pub(crate) overlay_list_offset: usize,
    pub(crate) overlay_preview: Rect,
    pub(crate) overlay_max_scroll: u16,
    pub(crate) overlay_max_scroll_x: u16,
    pub(crate) modal_cancel_btn: Rect,
    pub(crate) modal_confirm_btn: Rect,
    pub(crate) preview_image_area: Rect,
    pub(crate) search_tabs: [Rect; 4],
    pub(crate) search_file_chips: [Rect; 8],
    pub(crate) browse_filter_chips: [Rect; 4],
    pub(crate) browse_hide_joined_toggle: Rect,
    pub(crate) channel_info_tabs: [Rect; 3],
    pub(crate) channel_info_filter: Rect,
    pub(crate) channel_info_file_chips: [Rect; 8],
}

/// Visual line range (`start_line..end_line`) of a single rendered post in the wrapped stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PostSpan {
    pub(crate) post_id: Uuid,
    pub(crate) start_line: u16,
    pub(crate) end_line: u16,
}

/// Clickable hyperlink span on a single cached stream line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LineLink {
    pub(crate) col_offset: u16,
    pub(crate) width: u16,
    pub(crate) id: u64,
    pub(crate) url: String,
}

/// Hit-test metadata for an inline horizontal scrollbar rendered beneath an overflowing block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct InlineScrollbarHit {
    pub(crate) post_id: Uuid,
    /// Visual wrapped row index in the cached stream (comparable to `top_line + rel_row`).
    pub(crate) visual_line: u16,
    /// Left column offset within the stream `Rect` where `◂ ` begins.
    pub(crate) start_col: u16,
    /// Total display width of the inline scrollbar (`◂ ━━━━──── ▸`).
    pub(crate) width: u16,
    /// Maximum horizontal scroll offset for this block.
    pub(crate) max_scroll_x: u16,
}

/// Dismissible notification toast rendered above the composer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Banner {
    pub(crate) kind: BannerKind,
    pub(crate) text: String,
}

/// Per-workspace tracking of debounced server-side `@mention` user searches.
#[derive(Debug, Default)]
pub(crate) struct MentionSearchState {
    /// Normalized (trimmed lowercase) queries already fetched in the active workspace.
    pub(crate) searched_queries: HashSet<String>,
    /// Normalized query currently debouncing or in flight on the runtime, if any.
    pub(crate) pending_query: Option<String>,
}

impl MentionSearchState {
    /// Clears cached queries and pending state (on workspace switch, reset, or logout).
    pub(crate) fn clear(&mut self) {
        self.searched_queries.clear();
        self.pending_query = None;
    }
}
