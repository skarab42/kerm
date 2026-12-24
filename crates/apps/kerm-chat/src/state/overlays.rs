//! Modal overlay, picker, confirmation, and media preview state types.

use std::collections::BTreeMap;

use kerm_chat_api::models::{post::Post, user::PresenceState};
use kerm_tui::{ComposerStyle, Theme, configure_composer_textarea, new_composer_textarea};
pub(crate) use kerm_tui::{
    KeymapPickerState, NotifySettingsState, ThemePickerState, UpdateModalState, WhatsNewModalState,
};
use ratatui_textarea::{CursorMove, TextArea};
use rust_i18n::t;
use uuid::Uuid;

pub(crate) use super::media_preview::{MediaPreviewContent, MediaPreviewState, PreviewSource};

/// Number of 150ms UI ticks to wait after typing before issuing a live workspace search (300ms).
pub(crate) const SEARCH_DEBOUNCE_TICKS: u8 = 2;

/// Active tab inside the global Search & Saved modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SearchTab {
    #[default]
    Search,
    Saved,
}

impl SearchTab {
    /// Toggles between [`Self::Search`] and [`Self::Saved`].
    #[must_use]
    pub(crate) const fn toggled(self) -> Self {
        match self {
            Self::Search => Self::Saved,
            Self::Saved => Self::Search,
        }
    }
}

/// Per-tab kSuite plan-limitation flags for [`SearchModalState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct SearchLimitations {
    pub(crate) search: bool,
    pub(crate) saved: bool,
}

/// Pagination state for the message Search tab inside [`SearchModalState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct SearchPagination {
    pub(crate) page: u32,
    pub(crate) has_more: bool,
    pub(crate) loading_more: bool,
}

impl SearchPagination {
    /// Resets pagination back to an unloaded first page.
    pub(crate) const fn reset(&mut self) {
        self.page = 0;
        self.has_more = false;
        self.loading_more = false;
    }
}

/// Interactive state for the `Ctrl+F` / `/search` / `/saved` modal overlay.
#[derive(Debug, Clone)]
pub(crate) struct SearchModalState {
    pub(crate) tab: SearchTab,
    pub(crate) input: TextArea<'static>,
    pub(crate) submitted_query: String,
    pub(crate) results: Vec<Post>,
    pub(crate) matches: BTreeMap<Uuid, Vec<String>>,
    pub(crate) pagination: SearchPagination,
    pub(crate) saved_posts: Vec<Post>,
    pub(crate) saved_loaded: bool,
    pub(crate) loading: bool,
    pub(crate) debounce_ticks: u8,
    pub(crate) limitations: SearchLimitations,
    pub(crate) selected: usize,
    pub(crate) request_id: u64,
}

impl SearchModalState {
    /// Creates a new modal opened on the Search tab with an optional initial query.
    #[must_use]
    pub(crate) fn open_search(query: &str, theme: &Theme) -> Self {
        Self::new_with_tab(SearchTab::Search, query, theme)
    }

    /// Creates a new modal opened on the Saved (flagged posts) tab.
    #[must_use]
    pub(crate) fn open_saved(theme: &Theme) -> Self {
        Self::new_with_tab(SearchTab::Saved, "", theme)
    }

    fn new_with_tab(tab: SearchTab, query: &str, theme: &Theme) -> Self {
        let placeholder = tab_placeholder(tab);
        let mut input = new_composer_textarea(ComposerStyle::new(theme, &placeholder, true));
        let clean_query = crate::format::sanitize_terminal_text(query);
        if !clean_query.is_empty() {
            input.insert_str(&clean_query);
            input.move_cursor(CursorMove::End);
        }
        Self {
            tab,
            input,
            submitted_query: String::new(),
            results: Vec::new(),
            matches: BTreeMap::new(),
            pagination: SearchPagination::default(),
            saved_posts: Vec::new(),
            saved_loaded: false,
            loading: false,
            debounce_ticks: 0,
            limitations: SearchLimitations::default(),
            selected: 0,
            request_id: 0,
        }
    }

    /// Returns the single-line search/filter query text currently in the input buffer.
    #[must_use]
    pub(crate) fn query(&self) -> &str {
        self.input.lines().first().map_or("", String::as_str)
    }

    /// Updates the input textarea styling and tab-specific placeholder.
    pub(crate) fn configure_input(&mut self, theme: &Theme) {
        let placeholder = tab_placeholder(self.tab);
        configure_composer_textarea(
            &mut self.input,
            ComposerStyle::new(theme, &placeholder, true),
        );
    }

    /// Clears the input textarea while preserving theme styling and placeholder.
    pub(crate) fn clear_input(&mut self, theme: &Theme) {
        let placeholder = tab_placeholder(self.tab);
        self.input = new_composer_textarea(ComposerStyle::new(theme, &placeholder, true));
    }

    /// Returns whether the currently active tab's response reported `has_limitation`.
    #[must_use]
    pub(crate) const fn active_has_limitation(&self) -> bool {
        match self.tab {
            SearchTab::Search => self.limitations.search,
            SearchTab::Saved => self.limitations.saved,
        }
    }

    /// Clears stale Search tab results, fences in-flight responses, and arms debounce if non-empty.
    pub(crate) fn reset_search_results(&mut self, next_request_id: u64) {
        self.request_id = next_request_id;
        self.results.clear();
        self.matches.clear();
        self.pagination.reset();
        self.limitations.search = false;
        self.submitted_query.clear();
        self.loading = false;
        self.selected = 0;
        self.debounce_ticks = if self.query().trim().is_empty() {
            0
        } else {
            SEARCH_DEBOUNCE_TICKS
        };
    }
}

fn tab_placeholder(tab: SearchTab) -> String {
    match tab {
        SearchTab::Search => t!("search.placeholder_search").into_owned(),
        SearchTab::Saved => t!("search.placeholder_saved").into_owned(),
    }
}

impl PartialEq for SearchModalState {
    fn eq(&self, other: &Self) -> bool {
        self.tab == other.tab
            && self.query() == other.query()
            && self.submitted_query == other.submitted_query
            && self.matches == other.matches
            && self.pagination == other.pagination
            && self.saved_loaded == other.saved_loaded
            && self.loading == other.loading
            && self.debounce_ticks == other.debounce_ticks
            && self.limitations == other.limitations
            && self.selected == other.selected
            && self.request_id == other.request_id
            && posts_equal(&self.results, &other.results)
            && posts_equal(&self.saved_posts, &other.saved_posts)
    }
}

impl Eq for SearchModalState {}

fn posts_equal(a: &[Post], b: &[Post]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(lhs, rhs)| lhs.id == rhs.id && lhs.message == rhs.message)
}

/// Interactive confirmation state for deleting an own post (`d`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DeleteConfirmState {
    pub(crate) post_id: Uuid,
    pub(crate) channel_id: Uuid,
    pub(crate) preview: String,
}

/// Interactive confirmation state for marking all unread channels and threads as read (`Alt+Esc`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MarkAllReadConfirmState {
    pub(crate) channel_ids: Vec<Uuid>,
    pub(crate) include_threads: bool,
}

/// Interactive filterable emoji reaction picker state (`r` on a selected message).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReactionPickerState {
    pub(crate) post_id: Uuid,
    pub(crate) query: String,
    pub(crate) selected: usize,
}

/// Active modal overlay rendered above the main chat workspace.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum Overlay {
    #[default]
    None,
    Help,
    QuickSwitcher(QuickSwitcherState),
    ThemePicker(ThemePickerState),
    KeymapPicker(KeymapPickerState),
    StatusPicker(StatusPickerState),
    WorkspacePicker(WorkspacePickerState),
    DeleteConfirm(DeleteConfirmState),
    MarkAllReadConfirm(MarkAllReadConfirmState),
    BroadcastConfirm(Box<super::BroadcastConfirmState>),
    ReactionPicker(ReactionPickerState),
    MediaPreview(Box<MediaPreviewState>),
    PostItemsPicker(Box<super::PostItemsPickerState>),
    Search(Box<SearchModalState>),
    NotifySettings(NotifySettingsState),
    ChannelNotify(Box<super::ChannelNotifyState>),
    MoveChannel(Box<super::MoveChannelModalState>),
    SidebarActions(Box<super::SidebarActionsModalState>),
    CategoryInput(Box<super::CategoryInputModalState>),
    CategoryDeleteConfirm(super::CategoryDeleteConfirmState),
    CategorySort(super::CategorySortModalState),
    CategoryMarkReadConfirm(super::CategoryMarkReadConfirmState),
    DmPicker(Box<super::DmPickerState>),
    ScheduleModal(Box<super::ScheduleModalState>),
    RemindPicker(Box<super::RemindPickerState>),
    RemindersModal(Box<super::RemindersModalState>),
    PinnedPosts(Box<super::PinnedModalState>),
    Update(UpdateModalState),
    WhatsNew(WhatsNewModalState),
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

/// Clamps a list selection index into `0..len` (or `0` when empty).
pub(crate) const fn clamp_list_index(selected: &mut usize, len: usize) {
    if len == 0 {
        *selected = 0;
    } else if *selected >= len {
        *selected = len - 1;
    }
}

/// Interactive state for the `Ctrl+K` quick channel/DM switcher modal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct QuickSwitcherState {
    pub(crate) query: String,
    pub(crate) selected: usize,
}

impl super::AppState {
    /// Allocates a new monotonic request ID for media preview loads.
    pub(crate) const fn next_preview_request_id(&mut self) -> u64 {
        self.preview_request_id = self.preview_request_id.wrapping_add(1);
        self.preview_request_id
    }

    /// Opens a modal overlay, resetting transient scroll state and syncing composer focus.
    pub(crate) fn open_overlay(&mut self, overlay: Overlay) {
        if matches!(overlay, Overlay::Help) {
            self.help_scroll = 0;
        }
        self.overlay = overlay;
        self.sync_composer_focus();
    }

    /// Dismisses the active modal overlay, reverting live theme previews, resetting transient
    /// scroll state, and syncing composer focus.
    pub(crate) fn dismiss_overlay(&mut self) {
        if let Overlay::ThemePicker(picker) = self.take_overlay() {
            self.apply_theme_name(&picker.original);
        }
    }

    /// Consumes and clears the active modal overlay without reverting live theme previews,
    /// resetting transient scroll state and syncing composer focus.
    pub(crate) fn take_overlay(&mut self) -> Overlay {
        let previous = std::mem::take(&mut self.overlay);
        if matches!(previous, Overlay::Help) {
            self.help_scroll = 0;
        }
        if matches!(previous, Overlay::DmPicker(_)) {
            self.next_dm_search_request_id();
        }
        self.keymap.reset_pending();
        self.sync_composer_focus();
        previous
    }
}
