//! Global Search, Files & Saved modal state types.

use std::collections::BTreeMap;

use kerm_chat_api::models::{
    channel::Channel,
    post::{FileInfo, Post},
    user::User,
};
use kerm_chat_core::search::{FileTypeFilter, SearchOperatorCompletion, complete_search_operator};
use kerm_tui::{
    ComposerStyle, InlineCycleState, Theme, configure_composer_textarea, new_composer_textarea,
};
use ratatui_textarea::{CursorMove, TextArea};
use rust_i18n::t;
use uuid::Uuid;

/// Number of 150ms UI ticks to wait after typing before issuing a live workspace search (300ms).
pub(crate) const SEARCH_DEBOUNCE_TICKS: u8 = 2;

/// Active tab inside the global Search & Saved modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SearchTab {
    #[default]
    Search,
    Files,
    Saved,
}

impl SearchTab {
    /// All modal tabs in display order.
    pub(crate) const ALL: [Self; 3] = [Self::Search, Self::Files, Self::Saved];

    /// Cycles forward to the next tab (`Search -> Files -> Saved -> Search`).
    #[must_use]
    pub(crate) const fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }

    /// Cycles backward to the previous tab (`Search -> Saved -> Files -> Search`).
    #[must_use]
    pub(crate) const fn prev(self) -> Self {
        Self::ALL[(self as usize + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    /// Zero-based index of this tab in [`Self::ALL`].
    #[must_use]
    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    /// Resolves a tab from its zero-based index in [`Self::ALL`].
    #[must_use]
    pub(crate) const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Search),
            1 => Some(Self::Files),
            2 => Some(Self::Saved),
            _ => None,
        }
    }
}

/// Per-tab kSuite plan-limitation flags for [`SearchModalState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct SearchLimitations {
    pub(crate) search: bool,
    pub(crate) saved: bool,
}

/// Pagination state for paginated tabs inside [`SearchModalState`].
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

/// State dedicated to the Files tab inside [`SearchModalState`].
#[derive(Debug, Clone, Default)]
pub(crate) struct FileSearchState {
    pub(crate) files: Vec<FileInfo>,
    pub(crate) filter: FileTypeFilter,
    pub(crate) submitted_query: String,
    pub(crate) pagination: SearchPagination,
    pub(crate) has_limitation: bool,
    pub(crate) request_id: u64,
}

impl PartialEq for FileSearchState {
    fn eq(&self, other: &Self) -> bool {
        self.filter == other.filter
            && self.submitted_query == other.submitted_query
            && self.pagination == other.pagination
            && self.has_limitation == other.has_limitation
            && self.request_id == other.request_id
            && slices_equal_by(&self.files, &other.files, |a, b| {
                a.id == b.id && a.name == b.name
            })
    }
}

impl Eq for FileSearchState {}

/// Interactive state for the `Ctrl+F` / `/search` / `/saved` modal overlay.
#[derive(Debug, Clone)]
pub(crate) struct SearchModalState {
    pub(crate) tab: SearchTab,
    pub(crate) input: TextArea<'static>,
    pub(crate) submitted_query: String,
    pub(crate) results: Vec<Post>,
    pub(crate) matches: BTreeMap<Uuid, Vec<String>>,
    pub(crate) pagination: SearchPagination,
    pub(crate) file_search: FileSearchState,
    pub(crate) saved_posts: Vec<Post>,
    pub(crate) saved_loaded: bool,
    pub(crate) loading: bool,
    pub(crate) debounce_ticks: u8,
    pub(crate) limitations: SearchLimitations,
    pub(crate) selected: usize,
    pub(crate) request_id: u64,
    pub(crate) operator_cycle: InlineCycleState,
    pub(crate) operator_dismissed: bool,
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
            file_search: FileSearchState::default(),
            saved_posts: Vec::new(),
            saved_loaded: false,
            loading: false,
            debounce_ticks: 0,
            limitations: SearchLimitations::default(),
            selected: 0,
            request_id: 0,
            operator_cycle: InlineCycleState::default(),
            operator_dismissed: false,
        }
    }

    /// Returns the single-line search/filter query text currently in the input buffer.
    #[must_use]
    pub(crate) fn query(&self) -> &str {
        self.input.lines().first().map_or("", String::as_str)
    }

    /// Returns the loaded file results matching the active [`FileTypeFilter`].
    #[must_use]
    pub(crate) fn visible_files(&self) -> Vec<&FileInfo> {
        self.file_search
            .files
            .iter()
            .filter(|file| self.file_search.filter.matches(file))
            .collect()
    }

    /// Returns the localized input placeholder for the currently active tab.
    #[must_use]
    pub(crate) fn placeholder(&self) -> String {
        tab_placeholder(self.tab)
    }

    /// Resets any active operator completion cycle and dismissal flag.
    pub(crate) fn reset_operator_completion(&mut self) {
        self.operator_cycle.clear();
        self.operator_dismissed = false;
    }

    /// Updates the input textarea styling and tab-specific placeholder.
    pub(crate) fn configure_input(&mut self, theme: &Theme) {
        let placeholder = self.placeholder();
        configure_composer_textarea(
            &mut self.input,
            ComposerStyle::new(theme, &placeholder, true),
        );
    }

    /// Clears the input textarea while preserving theme styling and placeholder.
    pub(crate) fn clear_input(&mut self, theme: &Theme) {
        let placeholder = self.placeholder();
        self.input = new_composer_textarea(ComposerStyle::new(theme, &placeholder, true));
        self.reset_operator_completion();
    }

    /// Returns whether the currently active tab's response reported `has_limitation`.
    #[must_use]
    pub(crate) const fn active_has_limitation(&self) -> bool {
        match self.tab {
            SearchTab::Search => self.limitations.search,
            SearchTab::Files => self.file_search.has_limitation,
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

    /// Clears stale Files tab results, fences in-flight responses, and arms debounce if non-empty.
    pub(crate) fn reset_file_results(&mut self, next_request_id: u64) {
        self.file_search.request_id = next_request_id;
        self.file_search.files.clear();
        self.file_search.pagination.reset();
        self.file_search.has_limitation = false;
        self.file_search.submitted_query.clear();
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
        SearchTab::Files => t!("search.placeholder_files").into_owned(),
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
            && self.file_search == other.file_search
            && self.saved_loaded == other.saved_loaded
            && self.loading == other.loading
            && self.debounce_ticks == other.debounce_ticks
            && self.limitations == other.limitations
            && self.selected == other.selected
            && self.request_id == other.request_id
            && self.operator_cycle == other.operator_cycle
            && self.operator_dismissed == other.operator_dismissed
            && slices_equal_by(&self.results, &other.results, |a, b| {
                a.id == b.id && a.message == b.message
            })
            && slices_equal_by(&self.saved_posts, &other.saved_posts, |a, b| {
                a.id == b.id && a.message == b.message
            })
    }
}

impl Eq for SearchModalState {}

fn slices_equal_by<T>(a: &[T], b: &[T], eq: impl Fn(&T, &T) -> bool) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(lhs, rhs)| eq(lhs, rhs))
}

impl super::AppState {
    /// Computes active search-operator autocomplete candidates for `modal` when on the
    /// `Messages` or `Files` tab and not dismissed via `Esc`.
    #[must_use]
    pub(crate) fn search_operator_completion(
        &self,
        modal: &SearchModalState,
    ) -> Option<SearchOperatorCompletion> {
        if modal.operator_dismissed || !matches!(modal.tab, SearchTab::Search | SearchTab::Files) {
            return None;
        }
        let line = modal.query();
        let cursor = modal.input.cursor();
        let (row, col) = (cursor.0, cursor.1);
        let users: Vec<&User> = self.users.values().collect();
        let channels: Vec<&Channel> = self.channels.iter().collect();
        let today = kerm_tui::local_today();

        if let Some(active) = modal.operator_cycle.active_token_for(row, col, line) {
            let mut completed = complete_search_operator(
                active.query,
                active.query.chars().count(),
                &users,
                &channels,
                today,
            )?;
            completed.token_start = active.start_char;
            completed.token_end = active.end_char;
            return Some(completed);
        }
        complete_search_operator(line, col, &users, &channels, today)
    }
}
