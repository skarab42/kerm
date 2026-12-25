//! `Files` tab state for the Channel Info & Members modal (`Ctrl+Alt+I`).

use kerm_chat_api::models::post::FileInfo;
use kerm_chat_core::search::FileTypeFilter;

/// Paginated channel-files tab state inside [`super::ChannelInfoModalState`].
#[expect(
    clippy::struct_excessive_bools,
    reason = "tracks independent pagination, plan limitation, and loading flags"
)]
#[derive(Debug, Clone, Default)]
pub(crate) struct ChannelInfoFilesState {
    pub(crate) filter: FileTypeFilter,
    pub(crate) results: Vec<FileInfo>,
    pub(crate) selected: usize,
    pub(crate) page: u32,
    pub(crate) has_more: bool,
    pub(crate) has_limitation: bool,
    pub(crate) loaded: bool,
    pub(crate) loading: bool,
    pub(crate) loading_more: bool,
    pub(crate) error: Option<String>,
    pub(crate) request_id: u64,
}

impl PartialEq for ChannelInfoFilesState {
    fn eq(&self, other: &Self) -> bool {
        self.filter == other.filter
            && self.selected == other.selected
            && self.page == other.page
            && self.has_more == other.has_more
            && self.has_limitation == other.has_limitation
            && self.loaded == other.loaded
            && self.loading == other.loading
            && self.loading_more == other.loading_more
            && self.error == other.error
            && self.request_id == other.request_id
            && self.results.len() == other.results.len()
            && self
                .results
                .iter()
                .zip(&other.results)
                .all(|(a, b)| a.id == b.id)
    }
}

impl ChannelInfoFilesState {
    /// Resets paginated results and flags when switching [`FileTypeFilter`].
    pub(crate) fn reset_for_filter(&mut self, filter: FileTypeFilter) {
        self.filter = filter;
        self.results.clear();
        self.selected = 0;
        self.page = 0;
        self.has_more = false;
        self.has_limitation = false;
        self.loaded = false;
        self.loading = false;
        self.loading_more = false;
        self.error = None;
    }

    /// Returns `true` when either an initial load or next-page fetch is in flight.
    #[must_use]
    pub(crate) const fn is_busy(&self) -> bool {
        self.loading || self.loading_more
    }
}
