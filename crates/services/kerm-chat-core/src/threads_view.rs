//! Headless dedicated Threads inbox (`All` / `Unread`) state, pagination, and optimistic mutations.

use std::collections::HashSet;

use kerm_chat_api::models::thread::ThreadSummary;
use uuid::Uuid;

use crate::domain::{THREADS_PAGE_SIZE, ThreadsFilter};

/// Foreground loading lifecycle of the dedicated Threads inbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThreadsLoadPhase {
    /// No page has been loaded for the active filter yet.
    #[default]
    Unloaded,
    /// Foreground page request is in flight.
    Loading,
    /// At least one page has loaded for the active filter.
    Loaded,
}

/// Outcome of an optimistic local mark-read mutation on [`ThreadsInbox`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreadReadOutcome {
    /// `true` when the workspace-wide unread thread totals changed.
    pub totals_changed: bool,
    /// Row index removed from `threads` when filtering by [`ThreadsFilter::Unread`].
    pub removed_index: Option<usize>,
}

/// Headless state for the dedicated Threads view (`All` / `Unread` list, pagination, and counters).
#[derive(Debug, Default)]
pub struct ThreadsInbox {
    /// Active filter tab (`All` or `Unread`).
    pub filter: ThreadsFilter,
    /// Loaded thread summaries in server order.
    pub threads: Vec<ThreadSummary>,
    /// Foreground loading phase.
    pub load_phase: ThreadsLoadPhase,
    /// `true` while a `before=<last_id>` pagination request is in flight.
    pub loading_more: bool,
    /// `true` when more pages may be available from the server.
    pub has_more: bool,
    /// Monotonic request ID fencing stale list responses.
    pub request_id: u64,
    /// Workspace-wide unread followed thread count.
    pub unread_threads_count: u64,
    /// Workspace-wide unread mention count inside followed threads.
    pub unread_threads_mentions: u64,
    /// Threads explicitly followed or created locally during this session.
    pub followed_thread_ids: HashSet<Uuid>,
    /// Threads explicitly unfollowed locally during this session.
    pub unfollowed_thread_ids: HashSet<Uuid>,
    /// `true` when realtime thread follow/update events arrived outside the Threads view since
    /// the last full `All` snapshot load.
    pub snapshot_stale: bool,
}

impl ThreadsInbox {
    /// Returns `true` while a foreground list load is in flight.
    #[must_use]
    pub const fn is_loading(&self) -> bool {
        matches!(self.load_phase, ThreadsLoadPhase::Loading)
    }

    /// Returns `true` once the active filter has completed at least one load.
    #[must_use]
    pub const fn has_loaded(&self) -> bool {
        matches!(self.load_phase, ThreadsLoadPhase::Loaded)
    }

    /// Returns `true` when either an initial or paginated load is in flight.
    #[must_use]
    pub const fn is_any_loading(&self) -> bool {
        self.is_loading() || self.loading_more
    }

    /// Returns `true` when `thread_id` is known to be followed locally or in the loaded inbox.
    #[must_use]
    pub fn contains_thread(&self, thread_id: Uuid) -> bool {
        self.followed_thread_ids.contains(&thread_id)
            || self.threads.iter().any(|t| t.id == thread_id)
    }

    /// Returns `true` when `thread_id` was explicitly unfollowed during this session.
    #[must_use]
    pub fn is_explicitly_unfollowed(&self, thread_id: Uuid) -> bool {
        self.unfollowed_thread_ids.contains(&thread_id)
    }

    /// Returns `true` when a fresh, complete `All` followed-threads snapshot is loaded.
    #[must_use]
    pub fn is_complete_all_snapshot(&self) -> bool {
        self.filter == ThreadsFilter::All
            && self.has_loaded()
            && !self.has_more
            && !self.snapshot_stale
    }

    /// Marks `thread_id` as locally followed (e.g. after replying to or starting a thread).
    pub fn mark_followed(&mut self, thread_id: Uuid) {
        self.unfollowed_thread_ids.remove(&thread_id);
        self.followed_thread_ids.insert(thread_id);
    }

    /// Marks any loaded `All` snapshot as potentially stale after an out-of-view thread event.
    pub const fn mark_snapshot_stale(&mut self) {
        self.snapshot_stale = true;
    }

    /// Starts a fresh or refreshed page load for `filter`, returning the new `request_id`.
    pub fn begin_load(&mut self, filter: ThreadsFilter, clear_existing: bool) -> u64 {
        self.request_id = self.request_id.wrapping_add(1);
        self.filter = filter;
        self.loading_more = false;
        if clear_existing {
            self.threads.clear();
            self.load_phase = ThreadsLoadPhase::Loading;
            self.has_more = false;
        } else if !self.has_loaded() {
            self.load_phase = ThreadsLoadPhase::Loading;
        }
        self.request_id
    }

    /// Starts a `before=<last_id>` pagination load, returning `(request_id, before_id)` if eligible.
    pub fn begin_load_more(&mut self) -> Option<(u64, Uuid)> {
        if !self.has_more || self.is_loading() || self.loading_more {
            return None;
        }
        let last_id = self.threads.last()?.id;
        self.request_id = self.request_id.wrapping_add(1);
        self.loading_more = true;
        Some((self.request_id, last_id))
    }

    /// Applies a loaded page of threads if `request_id` and `filter` still match.
    pub fn apply_loaded(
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
        for summary in &incoming {
            self.unfollowed_thread_ids.remove(&summary.id);
        }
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
            if filter == ThreadsFilter::All {
                self.snapshot_stale = false;
            }
        }
        self.load_phase = ThreadsLoadPhase::Loaded;
        self.loading_more = false;
        true
    }

    /// Marks the active request as failed if `request_id` still matches.
    pub const fn fail_request(&mut self, request_id: u64) -> bool {
        if self.request_id != request_id {
            return false;
        }
        if matches!(self.load_phase, ThreadsLoadPhase::Loading) {
            self.load_phase = ThreadsLoadPhase::Unloaded;
        }
        self.loading_more = false;
        true
    }

    /// Resets all Threads inbox list state and unread counters (used on workspace switch / logout).
    pub fn reset(&mut self) {
        self.filter = ThreadsFilter::All;
        self.threads.clear();
        self.load_phase = ThreadsLoadPhase::Unloaded;
        self.loading_more = false;
        self.has_more = false;
        self.request_id = self.request_id.wrapping_add(1);
        self.unread_threads_count = 0;
        self.unread_threads_mentions = 0;
        self.followed_thread_ids.clear();
        self.unfollowed_thread_ids.clear();
        self.snapshot_stale = false;
    }

    /// Updates workspace-wide unread thread totals from a `UserThreadsResponse`.
    pub const fn apply_unread_totals(
        &mut self,
        total_unread_threads: u64,
        total_unread_mentions: u64,
    ) {
        self.unread_threads_count = total_unread_threads;
        self.unread_threads_mentions = total_unread_mentions;
    }

    /// Marks `thread_id` read locally and adjusts workspace-wide unread counters.
    pub fn mark_thread_read(&mut self, thread_id: Uuid) -> ThreadReadOutcome {
        let Some(pos) = self.threads.iter().position(|t| t.id == thread_id) else {
            return ThreadReadOutcome {
                totals_changed: false,
                removed_index: None,
            };
        };
        let was_unread = thread_is_unread(&self.threads[pos]);
        let mentions = self.threads[pos].unread_mentions;
        if was_unread {
            self.unread_threads_count = self.unread_threads_count.saturating_sub(1);
            self.unread_threads_mentions = self.unread_threads_mentions.saturating_sub(mentions);
        }
        let removed_index = if self.filter == ThreadsFilter::Unread {
            self.threads.remove(pos);
            Some(pos)
        } else {
            self.threads[pos].unread_replies = 0;
            self.threads[pos].unread_mentions = 0;
            None
        };
        ThreadReadOutcome {
            totals_changed: was_unread,
            removed_index,
        }
    }

    /// Marks `thread_id` unread locally and increments `unread_threads_count` if it was read.
    pub fn mark_thread_unread(&mut self, thread_id: Uuid) {
        if let Some(entry) = self.threads.iter_mut().find(|t| t.id == thread_id) {
            let was_unread = thread_is_unread(entry);
            entry.unread_replies = entry.unread_replies.max(1);
            if !was_unread {
                self.unread_threads_count = self.unread_threads_count.saturating_add(1);
            }
        }
    }

    /// Marks all followed threads as read locally.
    pub fn mark_all_read(&mut self) {
        self.unread_threads_count = 0;
        self.unread_threads_mentions = 0;
        if self.filter == ThreadsFilter::Unread {
            self.threads.clear();
            self.has_more = false;
        } else {
            for entry in &mut self.threads {
                entry.unread_replies = 0;
                entry.unread_mentions = 0;
            }
        }
    }

    /// Removes an unfollowed thread from the local list, updating unread totals if needed.
    /// Returns the removed row index when found.
    pub fn remove_unfollowed(&mut self, thread_id: Uuid) -> Option<usize> {
        self.followed_thread_ids.remove(&thread_id);
        self.unfollowed_thread_ids.insert(thread_id);
        let pos = self.threads.iter().position(|t| t.id == thread_id)?;
        let removed = self.threads.remove(pos);
        if thread_is_unread(&removed) {
            self.unread_threads_count = self.unread_threads_count.saturating_sub(1);
            self.unread_threads_mentions = self
                .unread_threads_mentions
                .saturating_sub(removed.unread_mentions);
        }
        Some(pos)
    }
}

/// Returns `true` when `summary` has unread replies or unread mentions.
#[must_use]
pub const fn thread_is_unread(summary: &ThreadSummary) -> bool {
    summary.unread_replies > 0 || summary.unread_mentions > 0
}

/// Returns the non-zero read-receipt timestamp in milliseconds for `summary`.
#[must_use]
pub fn thread_read_timestamp_ms(summary: &ThreadSummary) -> u64 {
    summary.last_reply_at.max(summary.post.create_at).max(1)
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::thread::ThreadSummary;
    use serde_json::json;
    use uuid::Uuid;

    use super::{ThreadsInbox, thread_is_unread, thread_read_timestamp_ms};
    use crate::domain::ThreadsFilter;

    fn make_summary(
        id: u128,
        unread_replies: u64,
        unread_mentions: u64,
    ) -> Result<ThreadSummary, serde_json::Error> {
        let tid = Uuid::from_u128(id);
        serde_json::from_value(json!({
            "id": tid,
            "reply_count": 2,
            "last_reply_at": 2_000,
            "last_viewed_at": 1_000,
            "unread_replies": unread_replies,
            "unread_mentions": unread_mentions,
            "post": {
                "id": tid,
                "channel_id": Uuid::from_u128(100),
                "user_id": Uuid::from_u128(10),
                "message": "root",
                "create_at": 1_500,
            }
        }))
    }

    #[test]
    fn optimistic_read_unread_and_unfollow_mutations_update_totals() -> Result<(), serde_json::Error>
    {
        let mut inbox = ThreadsInbox::default();
        inbox.apply_unread_totals(2, 1);
        let t1 = make_summary(1, 2, 1)?;
        let t2 = make_summary(2, 1, 0)?;
        assert!(thread_is_unread(&t1));
        assert_eq!(thread_read_timestamp_ms(&t1), 2_000);

        let req = inbox.begin_load(ThreadsFilter::Unread, true);
        assert!(inbox.apply_loaded(
            req,
            ThreadsFilter::Unread,
            false,
            vec![t1.clone(), t2.clone()]
        ));

        let outcome = inbox.mark_thread_read(t1.id);
        assert!(outcome.totals_changed);
        assert_eq!(outcome.removed_index, Some(0));
        assert_eq!(inbox.unread_threads_count, 1);
        assert_eq!(inbox.unread_threads_mentions, 0);

        assert_eq!(inbox.remove_unfollowed(t2.id), Some(0));
        assert_eq!(inbox.unread_threads_count, 0);
        assert_eq!(inbox.threads.len(), 0);
        Ok(())
    }
}
