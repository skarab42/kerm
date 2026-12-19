//! TUI-specific value types paired with UI-agnostic domain types re-exported from
//! [`kerm_chat_core::domain`] and [`kerm_chat_core::model`].

use std::collections::HashMap;

pub(crate) use kerm_chat_core::{
    domain::{
        ChannelEntry, EditingPost, LoadStatus, LoadedPostPage, MutedVisibility, PaginationState,
        SidebarHeader, SidebarMuteTarget, SidebarRow, SidebarSectionTitle, channel_kind_glyph,
    },
    model::{MAX_CHANNEL_POSTS_BUFFER, POSTS_PAGE_SIZE},
    realtime::RealtimeSyncState,
};
pub(crate) use kerm_tui::{BannerKind, CompletionVisibility};
use ratatui::{layout::Rect, text::Line};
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
    pub(crate) overlay_max_scroll: u16,
    pub(crate) overlay_max_scroll_x: u16,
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

/// Cached rendered message stream lines keyed by `(posts_revision, width, selection, focus, osc8)`.
#[derive(Debug, Default)]
pub(crate) struct MessageRenderCache {
    pub(crate) revision: u64,
    pub(crate) width: u16,
    pub(crate) selected_post_id: Option<Uuid>,
    pub(crate) messages_focused: bool,
    pub(crate) osc8_hyperlinks: bool,
    pub(crate) total_lines: u16,
    /// Cumulative wrapped-row offsets (`offsets[i]` = wrapped rows before logical line `i`).
    pub(crate) line_offsets: Vec<u32>,
    pub(crate) post_spans: Vec<PostSpan>,
    /// Maximum horizontal overflow per post (only populated for posts that overflow horizontally).
    pub(crate) post_max_scroll_x: HashMap<Uuid, u16>,
    /// Inline horizontal scrollbar hit targets for mouse click handling.
    pub(crate) scrollbar_hits: Vec<InlineScrollbarHit>,
    pub(crate) lines: Vec<Line<'static>>,
    /// Per-logical-line clickable hyperlink runs parallel to `lines`.
    pub(crate) line_links: Vec<Vec<LineLink>>,
}

/// Dismissible notification toast rendered above the composer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Banner {
    pub(crate) kind: BannerKind,
    pub(crate) text: String,
}
