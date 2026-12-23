//! Optimistic per-key request fencing and rollback tracking.

use std::{collections::HashMap, hash::Hash};

/// Tracks in-flight optimistic requests per key with monotonic request IDs and rollback payloads.
///
/// Starting a new request for an already-tracked key supersedes the earlier entry so that stale
/// completions or failures for the superseded ID are ignored without disturbing the newer state.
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
    /// Allocates the next monotonic request ID, stores `(id, rollback)` for `key` (superseding any
    /// earlier in-flight request for `key`), and returns `id`.
    pub fn start(&mut self, key: K, rollback: B) -> u64 {
        self.next_id = self.next_id.wrapping_add(1);
        let id = self.next_id;
        self.entries.insert(key, (id, rollback));
        id
    }

    /// Returns `true` iff `key` is currently tracked with `request_id`.
    #[must_use]
    pub fn matches(&self, key: &K, request_id: u64) -> bool {
        self.entries
            .get(key)
            .is_some_and(|(active_id, _)| *active_id == request_id)
    }

    /// Removes `key` iff its active ID equals `request_id`, returning `true` if removed.
    pub fn complete(&mut self, key: &K, request_id: u64) -> bool {
        if self.matches(key, request_id) {
            self.entries.remove(key);
            true
        } else {
            false
        }
    }

    /// If `key`'s active ID equals `request_id`, removes the entry and returns `Some(rollback)`;
    /// otherwise returns `None` without mutating any newer entry.
    pub fn take_rollback(&mut self, key: &K, request_id: u64) -> Option<B> {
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
    fn superseding_same_key_ignores_stale_complete_and_rollback() {
        let mut tracker = InFlightTracker::default();
        let old_id = tracker.start("post-1", false);
        let new_id = tracker.start("post-1", true);

        assert!(!tracker.matches(&"post-1", old_id));
        assert!(tracker.matches(&"post-1", new_id));
        assert!(!tracker.complete(&"post-1", old_id));
        assert_eq!(tracker.take_rollback(&"post-1", old_id), None);

        // Newer entry remains intact after stale operations.
        assert!(tracker.matches(&"post-1", new_id));
        assert_eq!(tracker.take_rollback(&"post-1", new_id), Some(true));
        assert!(tracker.is_empty());
        assert_eq!(tracker.take_rollback(&"post-1", new_id), None);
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
}
