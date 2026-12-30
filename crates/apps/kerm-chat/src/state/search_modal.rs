//! Global Search, Files, Mentions & Saved modal state types.

mod tabs;

use std::collections::BTreeMap;

use kerm_chat_api::models::{
    channel::Channel,
    post::{FileInfo, Post},
    user::User,
};
use kerm_chat_core::search::{SearchOperatorCompletion, complete_search_operator};
use kerm_tui::{
    CommonKeymap, ComposerStyle, InlineCycleState, Theme, configure_composer_textarea,
    modal_filterable_confirm_key, new_composer_textarea,
};
use ratatui_textarea::{CursorMove, TextArea};
use uuid::Uuid;

use self::tabs::slices_equal_by;
pub(crate) use self::tabs::{
    FileSearchState, MentionsSearchState, SearchLimitations, SearchPagination, SearchTab,
};

/// Number of 150ms UI ticks to wait after typing before issuing a live workspace search (300ms).
pub(crate) const SEARCH_DEBOUNCE_TICKS: u8 = 2;

/// Interactive state for the `Ctrl+F` / `Ctrl+Shift+M` / `/search` / `/mentions` / `/saved` modal.
#[derive(Debug, Clone)]
pub(crate) struct SearchModalState {
    pub(crate) tab: SearchTab,
    pub(crate) input: TextArea<'static>,
    pub(crate) submitted_query: String,
    pub(crate) results: Vec<Post>,
    pub(crate) matches: BTreeMap<Uuid, Vec<String>>,
    pub(crate) pagination: SearchPagination,
    pub(crate) file_search: FileSearchState,
    pub(crate) mentions: MentionsSearchState,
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
    pub(crate) fn open_search(query: &str, theme: &Theme, common: &CommonKeymap) -> Self {
        Self::new_with_tab(SearchTab::Search, query, theme, common)
    }

    /// Creates a new modal opened on the Recent Mentions tab.
    #[must_use]
    pub(crate) fn open_mentions(theme: &Theme, common: &CommonKeymap) -> Self {
        Self::new_with_tab(SearchTab::Mentions, "", theme, common)
    }

    /// Creates a new modal opened on the Saved (flagged posts) tab.
    #[must_use]
    pub(crate) fn open_saved(theme: &Theme, common: &CommonKeymap) -> Self {
        Self::new_with_tab(SearchTab::Saved, "", theme, common)
    }

    fn new_with_tab(tab: SearchTab, query: &str, theme: &Theme, common: &CommonKeymap) -> Self {
        let confirm = modal_filterable_confirm_key(common);
        let placeholder = tab.format_placeholder(confirm.as_deref());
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
            mentions: MentionsSearchState::default(),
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

    /// Returns the loaded file results matching the active [`kerm_chat_core::search::FileTypeFilter`].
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
    pub(crate) fn placeholder(&self, common: &CommonKeymap) -> String {
        let confirm = modal_filterable_confirm_key(common);
        self.tab.format_placeholder(confirm.as_deref())
    }

    /// Resets any active operator completion cycle and dismissal flag.
    pub(crate) fn reset_operator_completion(&mut self) {
        self.operator_cycle.clear();
        self.operator_dismissed = false;
    }

    /// Updates the input textarea styling and tab-specific placeholder.
    pub(crate) fn configure_input(&mut self, theme: &Theme, common: &CommonKeymap) {
        let placeholder = self.placeholder(common);
        configure_composer_textarea(
            &mut self.input,
            ComposerStyle::new(theme, &placeholder, true),
        );
    }

    /// Clears the input textarea while preserving theme styling and placeholder.
    pub(crate) fn clear_input(&mut self, theme: &Theme, common: &CommonKeymap) {
        let placeholder = self.placeholder(common);
        self.input = new_composer_textarea(ComposerStyle::new(theme, &placeholder, true));
        self.reset_operator_completion();
    }

    /// Returns whether the currently active tab's response reported `has_limitation`.
    #[must_use]
    pub(crate) const fn active_has_limitation(&self) -> bool {
        match self.tab {
            SearchTab::Search => self.limitations.search,
            SearchTab::Files => self.file_search.has_limitation,
            SearchTab::Mentions => self.mentions.has_limitation,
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

impl PartialEq for SearchModalState {
    fn eq(&self, other: &Self) -> bool {
        self.tab == other.tab
            && self.query() == other.query()
            && self.submitted_query == other.submitted_query
            && self.matches == other.matches
            && self.pagination == other.pagination
            && self.file_search == other.file_search
            && self.mentions == other.mentions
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
