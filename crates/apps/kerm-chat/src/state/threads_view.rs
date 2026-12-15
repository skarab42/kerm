//! Dedicated Threads view (`All` / `Unread`) state, selection, pagination, and local mutations.

use std::cell::Cell;

use kerm_chat_api::models::thread::ThreadSummary;
use uuid::Uuid;

use super::AppState;

/// Number of threads requested per page in the dedicated Threads view.
pub(crate) const THREADS_PAGE_SIZE: u16 = 30;

/// Prefetch next page when selection is within this many rows of the end.
const THREADS_PREFETCH_THRESHOLD: usize = 5;

/// Active primary workspace view shown to the right of the sidebar.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum MainView {
    /// Standard channel/DM message stream and composer.
    #[default]
    Channel,
    /// Dedicated followed-threads inbox (`All` / `Unread`).
    Threads,
}

/// Active tab filter inside the dedicated Threads view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ThreadsFilter {
    /// All followed threads.
    #[default]
    All,
    /// Only followed threads with unread replies or mentions.
    Unread,
}

impl ThreadsFilter {
    /// Returns the opposite filter tab (`All` ↔ `Unread`).
    #[must_use]
    pub(crate) const fn toggled(self) -> Self {
        if self.is_unread() {
            Self::All
        } else {
            Self::Unread
        }
    }

    /// Returns `true` when restricting queries to unread threads.
    #[must_use]
    pub(crate) const fn is_unread(self) -> bool {
        matches!(self, Self::Unread)
    }
}

/// Foreground loading lifecycle of the dedicated Threads view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ThreadsLoadPhase {
    #[default]
    Unloaded,
    Loading,
    Loaded,
}

/// State for the dedicated Threads view (`All` / `Unread` list, pagination, and selection).
#[derive(Debug, Default)]
pub(crate) struct ThreadsViewState {
    pub(crate) filter: ThreadsFilter,
    pub(crate) threads: Vec<ThreadSummary>,
    pub(crate) selected_index: usize,
    pub(crate) scroll_offset: Cell<usize>,
    pub(crate) load_phase: ThreadsLoadPhase,
    pub(crate) loading_more: bool,
    pub(crate) has_more: bool,
    pub(crate) request_id: u64,
}

impl ThreadsViewState {
    /// Returns `true` while a foreground list load is in flight.
    #[must_use]
    pub(crate) const fn is_loading(&self) -> bool {
        matches!(self.load_phase, ThreadsLoadPhase::Loading)
    }

    /// Returns `true` once the active filter has completed at least one load.
    #[must_use]
    pub(crate) const fn has_loaded(&self) -> bool {
        matches!(self.load_phase, ThreadsLoadPhase::Loaded)
    }
    /// Returns the currently highlighted thread summary, if any.
    #[must_use]
    pub(crate) fn selected_thread(&self) -> Option<&ThreadSummary> {
        self.threads.get(self.selected_index)
    }

    /// Returns the UUID of the currently highlighted thread, if any.
    #[must_use]
    pub(crate) fn selected_thread_id(&self) -> Option<Uuid> {
        self.selected_thread().map(|t| t.id)
    }

    /// Moves selection by `delta`, clamping to valid bounds.
    pub(crate) fn move_selection(&mut self, delta: isize) {
        if self.threads.is_empty() {
            self.selected_index = 0;
            return;
        }
        let max_idx = self.threads.len().saturating_sub(1);
        let next = self
            .selected_index
            .saturating_add_signed(delta)
            .min(max_idx);
        self.selected_index = next;
    }

    /// Returns `true` when selection is close enough to the end to prefetch another page.
    #[must_use]
    pub(crate) const fn should_prefetch_more(&self) -> bool {
        self.has_more
            && !self.is_loading()
            && !self.loading_more
            && !self.threads.is_empty()
            && self.selected_index + THREADS_PREFETCH_THRESHOLD >= self.threads.len()
    }

    /// Starts a fresh or refreshed page load for `filter`, returning the new `request_id`.
    pub(crate) fn begin_load(&mut self, filter: ThreadsFilter, clear_existing: bool) -> u64 {
        self.request_id = self.request_id.wrapping_add(1);
        self.filter = filter;
        self.loading_more = false;
        if clear_existing {
            self.threads.clear();
            self.selected_index = 0;
            self.scroll_offset.set(0);
            self.load_phase = ThreadsLoadPhase::Loading;
            self.has_more = false;
        } else if !self.has_loaded() {
            self.load_phase = ThreadsLoadPhase::Loading;
        }
        self.request_id
    }

    /// Starts a `before=<last_id>` pagination load, returning `(request_id, before_id)` if eligible.
    pub(crate) fn begin_load_more(&mut self) -> Option<(u64, Uuid)> {
        if !self.has_more || self.is_loading() || self.loading_more {
            return None;
        }
        let last_id = self.threads.last()?.id;
        self.request_id = self.request_id.wrapping_add(1);
        self.loading_more = true;
        Some((self.request_id, last_id))
    }

    /// Applies a loaded page of threads if `request_id` and `filter` still match.
    pub(crate) fn apply_loaded(
        &mut self,
        request_id: u64,
        filter: ThreadsFilter,
        append: bool,
        incoming: Vec<ThreadSummary>,
    ) -> bool {
        if self.request_id != request_id || self.filter != filter {
            return false;
        }
        let incoming_len = incoming.len();
        let prev_selected = self.selected_thread_id();
        if append {
            let before_len = self.threads.len();
            for summary in incoming {
                if !self.threads.iter().any(|t| t.id == summary.id) {
                    self.threads.push(summary);
                }
            }
            let added = self.threads.len() > before_len;
            self.has_more = added && incoming_len >= usize::from(THREADS_PAGE_SIZE);
        } else {
            self.threads = incoming;
            self.has_more = incoming_len >= usize::from(THREADS_PAGE_SIZE);
            self.restore_selection_by_id(prev_selected);
        }
        self.load_phase = ThreadsLoadPhase::Loaded;
        self.loading_more = false;
        self.clamp_selection();
        true
    }

    /// Marks the active request as failed if `request_id` still matches.
    pub(crate) const fn fail_request(&mut self, request_id: u64) -> bool {
        if self.request_id != request_id {
            return false;
        }
        if matches!(self.load_phase, ThreadsLoadPhase::Loading) {
            self.load_phase = ThreadsLoadPhase::Unloaded;
        }
        self.loading_more = false;
        true
    }

    /// Resets all Threads view state (used on workspace switch / logout).
    pub(crate) fn reset(&mut self) {
        self.filter = ThreadsFilter::All;
        self.threads.clear();
        self.selected_index = 0;
        self.scroll_offset.set(0);
        self.load_phase = ThreadsLoadPhase::Unloaded;
        self.loading_more = false;
        self.has_more = false;
        self.request_id = self.request_id.wrapping_add(1);
    }

    fn restore_selection_by_id(&mut self, prev_id: Option<Uuid>) {
        if let Some(id) = prev_id
            && let Some(pos) = self.threads.iter().position(|t| t.id == id)
        {
            self.selected_index = pos;
        }
    }

    fn remove_at(&mut self, pos: usize) -> ThreadSummary {
        let removed = self.threads.remove(pos);
        if pos < self.selected_index {
            self.selected_index = self.selected_index.saturating_sub(1);
        }
        self.clamp_selection();
        removed
    }

    fn clamp_selection(&mut self) {
        if self.threads.is_empty() {
            self.selected_index = 0;
            self.scroll_offset.set(0);
        } else if self.selected_index >= self.threads.len() {
            self.selected_index = self.threads.len() - 1;
        }
    }
}

impl AppState {
    /// Returns `true` when the dedicated Threads view is loading an initial or paginated page.
    #[must_use]
    pub(crate) const fn is_threads_view_loading(&self) -> bool {
        self.threads_view.is_loading() || self.threads_view.loading_more
    }

    /// Updates workspace-wide unread thread totals from a `UserThreadsResponse`.
    pub(crate) const fn apply_unread_threads_totals(
        &mut self,
        total_unread_threads: u64,
        total_unread_mentions: u64,
    ) {
        self.unread_threads_count = total_unread_threads;
        self.unread_threads_mentions = total_unread_mentions;
    }

    /// Marks `thread_id` read in local state and adjusts workspace-wide unread counters.
    ///
    /// Returns `true` when the workspace-wide unread thread totals changed.
    pub(crate) fn mark_thread_read_local(&mut self, thread_id: Uuid) -> bool {
        let Some(pos) = self
            .threads_view
            .threads
            .iter()
            .position(|t| t.id == thread_id)
        else {
            return false;
        };
        let was_unread = self.threads_view.threads[pos].unread_replies > 0
            || self.threads_view.threads[pos].unread_mentions > 0;
        let mentions = self.threads_view.threads[pos].unread_mentions;
        if was_unread {
            self.unread_threads_count = self.unread_threads_count.saturating_sub(1);
            self.unread_threads_mentions = self.unread_threads_mentions.saturating_sub(mentions);
        }
        if self.threads_view.filter == ThreadsFilter::Unread {
            let _ = self.threads_view.remove_at(pos);
        } else {
            self.threads_view.threads[pos].unread_replies = 0;
            self.threads_view.threads[pos].unread_mentions = 0;
        }
        was_unread
    }

    /// Marks `thread_id` unread in local state and increments workspace-wide unread count if needed.
    pub(crate) fn mark_thread_unread_local(&mut self, thread_id: Uuid) {
        if let Some(entry) = self
            .threads_view
            .threads
            .iter_mut()
            .find(|t| t.id == thread_id)
        {
            let was_unread = entry.unread_replies > 0 || entry.unread_mentions > 0;
            entry.unread_replies = entry.unread_replies.max(1);
            if !was_unread {
                self.unread_threads_count = self.unread_threads_count.saturating_add(1);
            }
        }
        if let Some(thread) = self.thread.as_deref_mut()
            && thread.root_post_id == thread_id
        {
            thread.last_marked_read_at = None;
        }
    }

    /// Marks all followed threads as read in local state.
    pub(crate) fn mark_all_threads_read_local(&mut self) {
        self.unread_threads_count = 0;
        self.unread_threads_mentions = 0;
        if self.threads_view.filter == ThreadsFilter::Unread {
            self.threads_view.threads.clear();
            self.threads_view.has_more = false;
            self.threads_view.clamp_selection();
        } else {
            for entry in &mut self.threads_view.threads {
                entry.unread_replies = 0;
                entry.unread_mentions = 0;
            }
        }
    }

    /// Removes an unfollowed thread from the local list and updates unread totals if needed.
    pub(crate) fn remove_unfollowed_thread_local(&mut self, thread_id: Uuid) {
        if let Some(pos) = self
            .threads_view
            .threads
            .iter()
            .position(|t| t.id == thread_id)
        {
            let removed = self.threads_view.remove_at(pos);
            if removed.unread_replies > 0 || removed.unread_mentions > 0 {
                self.unread_threads_count = self.unread_threads_count.saturating_sub(1);
                self.unread_threads_mentions = self
                    .unread_threads_mentions
                    .saturating_sub(removed.unread_mentions);
            }
        }
    }
}
