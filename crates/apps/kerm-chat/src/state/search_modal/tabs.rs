//! Tab enumeration and per-tab sub-state types for [`super::SearchModalState`].

use std::collections::BTreeMap;

use kerm_chat_api::models::post::{FileInfo, Post};
use kerm_chat_core::search::FileTypeFilter;
use uuid::Uuid;

/// Active tab inside the global Search, Files, Mentions & Saved modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SearchTab {
    #[default]
    Search,
    Files,
    Mentions,
    Saved,
}

impl SearchTab {
    /// All modal tabs in display order.
    pub(crate) const ALL: [Self; 4] = [Self::Search, Self::Files, Self::Mentions, Self::Saved];

    /// Cycles forward to the next tab (`Search -> Files -> Mentions -> Saved -> Search`).
    #[must_use]
    pub(crate) const fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }

    /// Cycles backward to the previous tab (`Search -> Saved -> Mentions -> Files -> Search`).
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
    pub(crate) fn from_index(index: usize) -> Option<Self> {
        Self::ALL.get(index).copied()
    }

    /// Formats the localized input placeholder for this tab using the active confirm key.
    #[must_use]
    pub(crate) fn format_placeholder(self, confirm_key: Option<&str>) -> String {
        match (self, confirm_key) {
            (Self::Search, Some(key)) => rust_i18n::t!("search.placeholder_search", key = key),
            (Self::Search, None) => rust_i18n::t!("search.placeholder_search_no_key"),
            (Self::Files, Some(key)) => rust_i18n::t!("search.placeholder_files", key = key),
            (Self::Files, None) => rust_i18n::t!("search.placeholder_files_no_key"),
            (Self::Mentions, _) => rust_i18n::t!("search.placeholder_mentions"),
            (Self::Saved, _) => rust_i18n::t!("search.placeholder_saved"),
        }
        .into_owned()
    }
}

/// Per-tab kSuite plan-limitation flags for [`super::SearchModalState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct SearchLimitations {
    pub(crate) search: bool,
    pub(crate) saved: bool,
}

/// Pagination state for paginated tabs inside [`super::SearchModalState`].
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

/// State dedicated to the Files tab inside [`super::SearchModalState`].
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

/// State dedicated to the Recent Mentions tab inside [`super::SearchModalState`].
#[derive(Debug, Clone, Default)]
pub(crate) struct MentionsSearchState {
    pub(crate) posts: Vec<Post>,
    pub(crate) matches: BTreeMap<Uuid, Vec<String>>,
    pub(crate) query: String,
    pub(crate) loaded: bool,
    pub(crate) pagination: SearchPagination,
    pub(crate) has_limitation: bool,
    pub(crate) request_id: u64,
}

impl PartialEq for MentionsSearchState {
    fn eq(&self, other: &Self) -> bool {
        let same_meta = (
            self.loaded,
            self.has_limitation,
            self.request_id,
            self.pagination,
            &self.query,
            &self.matches,
        ) == (
            other.loaded,
            other.has_limitation,
            other.request_id,
            other.pagination,
            &other.query,
            &other.matches,
        );
        same_meta
            && slices_equal_by(&self.posts, &other.posts, |a, b| {
                a.id == b.id && a.message == b.message
            })
    }
}

impl Eq for MentionsSearchState {}

pub(super) fn slices_equal_by<T>(a: &[T], b: &[T], eq: impl Fn(&T, &T) -> bool) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(lhs, rhs)| eq(lhs, rhs))
}
