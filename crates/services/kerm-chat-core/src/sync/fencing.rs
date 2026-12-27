//! Optimistic per-key request fencing and rollback tracking.

use std::{borrow::Borrow, collections::HashMap, hash::Hash};

/// Tracks in-flight optimistic requests per key with monotonic request IDs and rollback payloads.
///
/// Starting a new request for an already-tracked key supersedes the earlier request ID while
/// preserving the original rollback baseline (the last server-confirmed value), so stale
/// completions or failures for superseded IDs are ignored and a failure of the latest request
/// rolls back to the original baseline rather than an intermediate optimistic state.
#[derive(Debug, Clone)]
pub struct InFlightTracker<K, B = ()> {
    next_id: u64,
    entries: HashMap<K, (u64, B)>,
}

impl<K, B> Default for InFlightTracker<K, B> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K, B> InFlightTracker<K, B> {
    /// Creates an empty [`InFlightTracker`].
    #[must_use]
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    /// Creates an empty [`InFlightTracker`] with at least the specified capacity.
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            next_id: 0,
            entries: HashMap::with_capacity(capacity),
        }
    }

    /// Clears all in-flight entries while keeping the monotonic ID counter advancing so IDs never
    /// collide across resets.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Returns `true` if no in-flight entries are currently tracked.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns the number of keys with an active in-flight entry.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

impl<K: Eq + Hash, B> InFlightTracker<K, B> {
    /// Allocates the next monotonic request ID and tracks `key`, returning `id`.
    ///
    /// If `key` is not currently tracked, stores `(id, rollback)`. If `key` already has an
    /// in-flight entry, updates only its active request ID to `id` and preserves the original
    /// `rollback` baseline (the last server-confirmed value), so rapid overlapping mutations
    /// (`A -> B -> C`) roll back to `A` rather than `B` if the latest request fails.
    ///
    /// Callers **must** call [`complete`](Self::complete) (or [`clear_key`](Self::clear_key)) when
    /// a write is confirmed so completed entries neither accumulate nor poison the rollback
    /// baseline of subsequent mutations.
    pub fn start(&mut self, key: K, rollback: B) -> u64 {
        self.next_id = self.next_id.wrapping_add(1);
        let id = self.next_id;
        self.entries
            .entry(key)
            .and_modify(|(active_id, _)| *active_id = id)
            .or_insert((id, rollback));
        id
    }

    /// Returns `true` if `key` currently has an active in-flight entry regardless of request ID.
    #[must_use]
    pub fn contains_key<Q: ?Sized + Hash + Eq>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.entries.contains_key(key)
    }

    /// Returns `true` iff `key` is currently tracked with `request_id`.
    #[must_use]
    pub fn matches<Q: ?Sized + Hash + Eq>(&self, key: &Q, request_id: u64) -> bool
    where
        K: Borrow<Q>,
    {
        self.entries
            .get(key)
            .is_some_and(|(active_id, _)| *active_id == request_id)
    }

    /// Removes `key` iff its active ID equals `request_id`, returning `true` if removed.
    pub fn complete<Q: ?Sized + Hash + Eq>(&mut self, key: &Q, request_id: u64) -> bool
    where
        K: Borrow<Q>,
    {
        if self.matches(key, request_id) {
            self.entries.remove(key);
            true
        } else {
            false
        }
    }

    /// Removes any tracked entry for `key` regardless of request ID (for example, on external
    /// server confirmation such as a WebSocket event), returning `true` if an entry was present.
    pub fn clear_key<Q: ?Sized + Hash + Eq>(&mut self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.entries.remove(key).is_some()
    }

    /// If `key`'s active ID equals `request_id`, removes the entry and returns `Some(rollback)`;
    /// otherwise returns `None` without mutating any newer entry.
    pub fn take_rollback<Q: ?Sized + Hash + Eq>(&mut self, key: &Q, request_id: u64) -> Option<B>
    where
        K: Borrow<Q>,
    {
        if self.matches(key, request_id) {
            self.entries.remove(key).map(|(_, rollback)| rollback)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::InFlightTracker;

    #[test]
    fn monotonic_ids_advance_across_calls_and_clear() {
        let mut tracker: InFlightTracker<&str, bool> = InFlightTracker::new();
        assert!(tracker.is_empty());
        assert_eq!(tracker.len(), 0);

        let id1 = tracker.start("a", false);
        let id2 = tracker.start("b", true);
        assert_eq!(id1, 1);
        assert_eq!(id2, 2);
        assert_eq!(tracker.len(), 2);
        assert!(!tracker.is_empty());

        tracker.clear();
        assert!(tracker.is_empty());
        assert_eq!(tracker.len(), 0);
        assert!(!tracker.matches(&"a", id1));
        assert!(!tracker.matches(&"b", id2));

        let id3 = tracker.start("a", true);
        assert_eq!(id3, 3);
        assert!(tracker.matches(&"a", id3));
    }

    #[test]
    fn superseding_same_key_preserves_original_baseline_and_ignores_stale_ops() {
        let mut tracker = InFlightTracker::default();
        // Rapid A -> B -> C: original server-confirmed baseline is "A".
        let id1 = tracker.start("post-1", "A");
        let id2 = tracker.start("post-1", "B");

        assert!(!tracker.matches(&"post-1", id1));
        assert!(tracker.matches(&"post-1", id2));
        assert!(!tracker.complete(&"post-1", id1));
        assert_eq!(tracker.take_rollback(&"post-1", id1), None);

        // Latest request fails -> rolls back to original baseline "A", not intermediate "B".
        assert!(tracker.matches(&"post-1", id2));
        assert_eq!(tracker.take_rollback(&"post-1", id2), Some("A"));
        assert!(tracker.is_empty());
        assert_eq!(tracker.take_rollback(&"post-1", id2), None);

        // Once the entry is cleared, a subsequent start establishes a fresh baseline.
        let id3 = tracker.start("post-1", "C");
        assert_eq!(tracker.take_rollback(&"post-1", id3), Some("C"));
    }

    #[test]
    fn complete_removes_matching_entry_and_leaves_independent_keys() {
        let mut tracker: InFlightTracker<&str> = InFlightTracker::new();
        let id_a = tracker.start("a", ());
        let id_b = tracker.start("b", ());

        assert!(tracker.complete(&"a", id_a));
        assert!(!tracker.matches(&"a", id_a));
        assert!(!tracker.complete(&"a", id_a));

        assert!(tracker.matches(&"b", id_b));
        assert_eq!(tracker.len(), 1);
        assert_eq!(tracker.take_rollback(&"b", id_b), Some(()));
        assert!(tracker.is_empty());
    }

    #[test]
    fn borrow_lookups_work_with_str_on_string_keys() {
        let mut tracker: InFlightTracker<String, &'static str> = InFlightTracker::new();
        let id1 = tracker.start("post-1".to_owned(), "initial");
        let id2 = tracker.start("post-2".to_owned(), "saved");

        assert!(tracker.matches("post-1", id1));
        assert!(!tracker.matches("post-1", id2));
        assert!(!tracker.matches("missing", id1));

        assert!(tracker.complete("post-1", id1));
        assert!(!tracker.matches("post-1", id1));
        assert!(!tracker.complete("post-1", id1));

        assert_eq!(tracker.take_rollback("post-2", id2), Some("saved"));
        assert!(tracker.is_empty());
    }

    #[test]
    fn clear_key_removes_tracked_entry_without_request_id() {
        let mut tracker: InFlightTracker<String, bool> = InFlightTracker::new();
        let id_a = tracker.start("post-a".to_owned(), false);
        let id_b = tracker.start("post-b".to_owned(), true);

        assert!(!tracker.clear_key("missing"));
        assert_eq!(tracker.len(), 2);

        assert!(tracker.clear_key("post-a"));
        assert!(!tracker.clear_key("post-a"));
        assert!(!tracker.matches("post-a", id_a));
        assert_eq!(tracker.take_rollback("post-a", id_a), None);

        // Other keys remain untouched.
        assert!(tracker.matches("post-b", id_b));
        assert_eq!(tracker.len(), 1);
    }

    #[test]
    fn contains_key_tracks_lifecycle_with_borrowed_lookups() {
        let mut tracker: InFlightTracker<String, bool> = InFlightTracker::new();
        assert!(!tracker.contains_key("cat-1"));

        let id1 = tracker.start("cat-1".to_owned(), false);
        let _id2 = tracker.start("cat-2".to_owned(), true);
        let _id3 = tracker.start("cat-3".to_owned(), false);
        assert!(tracker.contains_key("cat-1"));
        assert!(tracker.contains_key("cat-2"));
        assert!(tracker.contains_key("cat-3"));
        assert!(!tracker.contains_key("missing"));

        assert!(tracker.complete("cat-1", id1));
        assert!(!tracker.contains_key("cat-1"));
        assert!(tracker.contains_key("cat-2"));

        assert!(tracker.clear_key("cat-2"));
        assert!(!tracker.contains_key("cat-2"));
        assert!(tracker.contains_key("cat-3"));

        tracker.clear();
        assert!(!tracker.contains_key("cat-3"));
    }
}
