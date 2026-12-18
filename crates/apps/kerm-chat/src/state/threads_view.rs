//! Dedicated Threads view (`All` / `Unread`) TUI selection & scroll state over [`ThreadsInbox`].

use std::cell::Cell;

use kerm_chat_api::models::thread::ThreadSummary;
#[cfg(test)]
pub(crate) use kerm_chat_core::threads_view::ThreadsLoadPhase;
pub(crate) use kerm_chat_core::{
    domain::{MainView, THREADS_PAGE_SIZE, ThreadsFilter},
    threads_view::ThreadsInbox,
};
use uuid::Uuid;

use super::AppState;

/// Prefetch next page when selection is within this many rows of the end.
const THREADS_PREFETCH_THRESHOLD: usize = 5;

/// TUI state for the dedicated Threads view (headless [`ThreadsInbox`] + selection/scroll).
#[derive(Debug, Default)]
pub(crate) struct ThreadsViewState {
    pub(crate) inbox: ThreadsInbox,
    pub(crate) selected_index: usize,
    pub(crate) scroll_offset: Cell<usize>,
}

impl ThreadsViewState {
    /// Returns the currently highlighted thread summary, if any.
    #[must_use]
    pub(crate) fn selected_thread(&self) -> Option<&ThreadSummary> {
        self.inbox.threads.get(self.selected_index)
    }

    /// Returns the UUID of the currently highlighted thread, if any.
    #[must_use]
    pub(crate) fn selected_thread_id(&self) -> Option<Uuid> {
        self.selected_thread().map(|t| t.id)
    }

    /// Moves selection by `delta`, clamping to valid bounds.
    pub(crate) fn move_selection(&mut self, delta: isize) {
        if self.inbox.threads.is_empty() {
            self.selected_index = 0;
            return;
        }
        let max_idx = self.inbox.threads.len().saturating_sub(1);
        let next = self
            .selected_index
            .saturating_add_signed(delta)
            .min(max_idx);
        self.selected_index = next;
    }

    /// Returns `true` when selection is close enough to the end to prefetch another page.
    #[must_use]
    pub(crate) const fn should_prefetch_more(&self) -> bool {
        self.inbox.has_more
            && !self.inbox.is_loading()
            && !self.inbox.loading_more
            && !self.inbox.threads.is_empty()
            && self.selected_index + THREADS_PREFETCH_THRESHOLD >= self.inbox.threads.len()
    }

    /// Starts a fresh or refreshed page load for `filter`, returning the new `request_id`.
    pub(crate) fn begin_load(&mut self, filter: ThreadsFilter, clear_existing: bool) -> u64 {
        let req = self.inbox.begin_load(filter, clear_existing);
        if clear_existing {
            self.selected_index = 0;
            self.scroll_offset.set(0);
        }
        req
    }

    /// Applies a loaded page of threads if `request_id` and `filter` still match.
    pub(crate) fn apply_loaded(
        &mut self,
        request_id: u64,
        filter: ThreadsFilter,
        append: bool,
        incoming: Vec<ThreadSummary>,
    ) -> bool {
        let prev_selected = self.selected_thread_id();
        if !self
            .inbox
            .apply_loaded(request_id, filter, append, incoming)
        {
            return false;
        }
        if !append {
            self.restore_selection_by_id(prev_selected);
        }
        self.clamp_selection();
        true
    }

    /// Resets all Threads view state and unread counters (used on workspace switch / logout).
    pub(crate) fn reset(&mut self) {
        self.inbox.reset();
        self.selected_index = 0;
        self.scroll_offset.set(0);
    }

    fn restore_selection_by_id(&mut self, prev_id: Option<Uuid>) {
        if let Some(id) = prev_id
            && let Some(pos) = self.inbox.threads.iter().position(|t| t.id == id)
        {
            self.selected_index = pos;
        }
    }

    fn adjust_selection_after_remove(&mut self, pos: usize) {
        if pos < self.selected_index {
            self.selected_index = self.selected_index.saturating_sub(1);
        }
        self.clamp_selection();
    }

    fn clamp_selection(&mut self) {
        if self.inbox.threads.is_empty() {
            self.selected_index = 0;
            self.scroll_offset.set(0);
        } else if self.selected_index >= self.inbox.threads.len() {
            self.selected_index = self.inbox.threads.len() - 1;
        }
    }
}

impl AppState {
    /// Returns `true` when the dedicated Threads view is loading an initial or paginated page.
    #[must_use]
    pub(crate) const fn is_threads_view_loading(&self) -> bool {
        self.threads_view.inbox.is_any_loading()
    }

    /// Updates workspace-wide unread thread totals from a `UserThreadsResponse`.
    pub(crate) const fn apply_unread_threads_totals(
        &mut self,
        total_unread_threads: u64,
        total_unread_mentions: u64,
    ) {
        self.threads_view
            .inbox
            .apply_unread_totals(total_unread_threads, total_unread_mentions);
    }

    /// Marks `thread_id` read in local state and adjusts workspace-wide unread counters.
    ///
    /// Returns `true` when the workspace-wide unread thread totals changed.
    pub(crate) fn mark_thread_read_local(&mut self, thread_id: Uuid) -> bool {
        let outcome = self.threads_view.inbox.mark_thread_read(thread_id);
        if let Some(pos) = outcome.removed_index {
            self.threads_view.adjust_selection_after_remove(pos);
        }
        outcome.totals_changed
    }

    /// Marks `thread_id` unread in local state and increments workspace-wide unread count if needed.
    pub(crate) fn mark_thread_unread_local(&mut self, thread_id: Uuid) {
        self.threads_view.inbox.mark_thread_unread(thread_id);
        if let Some(thread) = self.thread.as_deref_mut()
            && thread.session.root_post_id == thread_id
        {
            thread.session.last_marked_read_at = None;
        }
    }

    /// Marks all followed threads as read in local state.
    pub(crate) fn mark_all_threads_read_local(&mut self) {
        self.threads_view.inbox.mark_all_read();
        if self.threads_view.inbox.filter == ThreadsFilter::Unread {
            self.threads_view.clamp_selection();
        }
    }

    /// Removes an unfollowed thread from the local list and updates unread totals if needed.
    pub(crate) fn remove_unfollowed_thread_local(&mut self, thread_id: Uuid) {
        if let Some(pos) = self.threads_view.inbox.remove_unfollowed(thread_id) {
            self.threads_view.adjust_selection_after_remove(pos);
        }
    }
}
