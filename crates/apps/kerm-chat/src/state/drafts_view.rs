//! Dedicated Drafts & Scheduled view TUI selection, tab, and scroll state.

use std::{cell::Cell, collections::HashSet};

pub(crate) use kerm_chat_core::{
    domain::DraftsTab,
    scheduled::{ScheduledPostEntry, ScheduledStore},
};
use uuid::Uuid;

use super::{AppState, DraftEntry, SidebarRow};

/// TUI state for the dedicated `Drafts & Scheduled` view (`Drafts` / `Scheduled` tabs).
#[derive(Debug, Default)]
pub(crate) struct DraftsViewState {
    pub(crate) tab: DraftsTab,
    pub(crate) selected_index: usize,
    pub(crate) scroll_offset: Cell<usize>,
    pub(crate) scheduled_request_id: u64,
    pub(crate) in_flight_send_now: HashSet<Uuid>,
}

impl DraftsViewState {
    /// Moves selection by `delta`, clamping to `0..count`.
    pub(crate) fn move_selection(&mut self, delta: isize, count: usize) {
        if count == 0 {
            self.selected_index = 0;
            return;
        }
        let max_idx = count.saturating_sub(1);
        self.selected_index = self
            .selected_index
            .saturating_add_signed(delta)
            .min(max_idx);
    }

    /// Jumps selection to the first (`top = true`) or last (`top = false`) row.
    pub(crate) fn jump_edge(&mut self, top: bool, count: usize) {
        if count == 0 {
            self.selected_index = 0;
            self.scroll_offset.set(0);
            return;
        }
        self.selected_index = if top { 0 } else { count - 1 };
    }

    /// Clamps selection to valid bounds for `count` items.
    pub(crate) fn clamp_selection(&mut self, count: usize) {
        if count == 0 {
            self.selected_index = 0;
            self.scroll_offset.set(0);
        } else if self.selected_index >= count {
            self.selected_index = count - 1;
        }
    }

    /// Allocates a new monotonic request ID for scheduled-post list refreshes and mutations.
    pub(crate) const fn next_scheduled_request_id(&mut self) -> u64 {
        self.scheduled_request_id = self.scheduled_request_id.wrapping_add(1);
        self.scheduled_request_id
    }

    /// Resets selection, scroll, and tab (used on workspace switch / logout).
    pub(crate) fn reset(&mut self) {
        self.tab = DraftsTab::Drafts;
        self.selected_index = 0;
        self.scroll_offset.set(0);
        self.scheduled_request_id = self.scheduled_request_id.wrapping_add(1);
        self.in_flight_send_now.clear();
    }
}

impl AppState {
    /// Returns the combined count of active drafts and scheduled posts for the sidebar badge.
    #[must_use]
    pub(crate) fn total_drafts_and_scheduled_count(&self) -> usize {
        self.drafts.len() + self.scheduled.len()
    }

    /// Returns the item count of the currently active tab in the Drafts & Scheduled view.
    #[must_use]
    pub(crate) fn active_drafts_tab_len(&self) -> usize {
        match self.drafts_view.tab {
            DraftsTab::Drafts => self.drafts.len(),
            DraftsTab::Scheduled => self.scheduled.len(),
        }
    }

    /// Returns all active drafts sorted by `update_at` descending.
    #[must_use]
    pub(crate) fn sorted_draft_entries(&self) -> Vec<DraftEntry> {
        self.drafts.sorted_entries()
    }

    /// Returns all scheduled posts sorted ascending by `scheduled_at`.
    #[must_use]
    pub(crate) fn sorted_scheduled_entries(&self) -> Vec<ScheduledPostEntry> {
        self.scheduled.sorted_entries()
    }

    /// Returns the currently highlighted draft in the Drafts & Scheduled view (when on `Drafts` tab).
    #[must_use]
    pub(crate) fn selected_drafts_view_draft(&self) -> Option<DraftEntry> {
        self.selected_tab_item(DraftsTab::Drafts, || self.drafts.sorted_entries())
    }

    /// Returns the currently highlighted scheduled post (when on `Scheduled` tab).
    #[must_use]
    pub(crate) fn selected_drafts_view_scheduled(&self) -> Option<ScheduledPostEntry> {
        self.selected_tab_item(DraftsTab::Scheduled, || self.scheduled.sorted_entries())
    }

    fn selected_tab_item<T>(&self, tab: DraftsTab, fetch: impl FnOnce() -> Vec<T>) -> Option<T> {
        (self.drafts_view.tab == tab)
            .then(|| fetch().into_iter().nth(self.drafts_view.selected_index))
            .flatten()
    }

    /// Clamps the Drafts & Scheduled view selection after drafts or scheduled posts mutate.
    pub(crate) fn clamp_drafts_view_selection(&mut self) {
        let len = self.active_drafts_tab_len();
        self.drafts_view.clamp_selection(len);
    }

    /// Returns `true` when the pinned `Drafts` view entry is highlighted in the sidebar.
    #[must_use]
    pub(crate) fn is_drafts_view_selected(&self) -> bool {
        self.sidebar_rows
            .get(self.selected_row)
            .is_some_and(|r| matches!(r, SidebarRow::DraftsView))
    }

    /// Moves sidebar highlight to the pinned `Drafts` view row if present.
    pub(crate) fn select_drafts_view_row(&mut self) {
        self.select_sidebar_row_where(|row| matches!(row, SidebarRow::DraftsView));
    }
}
