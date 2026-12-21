//! Typing indicator tracking, expiry, send throttling, and locale-agnostic summary.

use std::{
    collections::HashMap,
    hash::BuildHasher,
    time::{Duration, Instant},
};

use kerm_chat_api::models::user::User;
use uuid::Uuid;

pub use crate::domain::TypingIndicator;

/// Duration before a received `client-user_typing` indicator expires automatically.
pub const TYPING_INDICATOR_TTL: Duration = Duration::from_secs(5);

/// Minimum interval between outgoing `client-user_typing` broadcasts per scope.
pub const TYPING_SEND_THROTTLE: Duration = Duration::from_secs(4);

/// Scope of a typing indicator: a channel plus an optional thread root post ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TypingScope {
    /// Channel UUID where typing occurs.
    pub channel_id: Uuid,
    /// Optional root post UUID (`None` for top-level channel typing, `Some` for thread typing).
    pub parent_id: Option<Uuid>,
}

impl TypingScope {
    /// Creates a top-level channel typing scope (`parent_id = None`).
    #[must_use]
    pub const fn channel(channel_id: Uuid) -> Self {
        Self::new(channel_id, None)
    }

    /// Creates a thread-scoped typing key (`parent_id = Some(root_post_id)`).
    #[must_use]
    pub const fn thread(channel_id: Uuid, root_post_id: Uuid) -> Self {
        Self::new(channel_id, Some(root_post_id))
    }

    /// Creates a typing scope for `channel_id` and optional `parent_id`.
    #[must_use]
    pub const fn new(channel_id: Uuid, parent_id: Option<Uuid>) -> Self {
        Self {
            channel_id,
            parent_id,
        }
    }
}

/// Tracks active remote typing and voice-recording indicators plus outgoing typing broadcast
/// throttling per [`TypingScope`].
#[derive(Debug, Default)]
pub struct TypingTracker {
    entries: HashMap<(TypingScope, Uuid), Instant>,
    recording_entries: HashMap<(TypingScope, Uuid), Instant>,
    last_sent: HashMap<TypingScope, Instant>,
}

impl TypingTracker {
    /// Creates an empty [`TypingTracker`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records that `user_id` is currently typing in `scope`.
    pub fn record(&mut self, scope: TypingScope, user_id: Uuid) {
        self.record_at(scope, user_id, Instant::now());
    }

    /// Records that `user_id` was seen typing in `scope` at `now`.
    pub fn record_at(&mut self, scope: TypingScope, user_id: Uuid, now: Instant) {
        self.entries.insert((scope, user_id), now);
    }

    /// Records that `user_id` is currently recording a voice message in `scope`.
    pub fn record_recording(&mut self, scope: TypingScope, user_id: Uuid) {
        self.record_recording_at(scope, user_id, Instant::now());
    }

    /// Records that `user_id` was seen recording a voice message in `scope` at `now`.
    pub fn record_recording_at(&mut self, scope: TypingScope, user_id: Uuid, now: Instant) {
        self.recording_entries.insert((scope, user_id), now);
    }

    /// Clears all tracked remote typing and recording indicators (for example on channel switch or
    /// disconnect).
    pub fn clear(&mut self) {
        self.entries.clear();
        self.recording_entries.clear();
    }

    /// Returns `true` when no remote users are currently tracked as typing or recording.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.recording_entries.is_empty()
    }

    /// Returns the total number of tracked remote typing and recording entries (before pruning).
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len() + self.recording_entries.len()
    }

    /// Returns `true` when `user_id` is currently tracked as typing in `scope`.
    #[must_use]
    pub fn contains(&self, scope: TypingScope, user_id: &Uuid) -> bool {
        self.entries.contains_key(&(scope, *user_id))
    }

    /// Returns `true` when `user_id` is currently tracked as recording in `scope`.
    #[must_use]
    pub fn contains_recording(&self, scope: TypingScope, user_id: &Uuid) -> bool {
        self.recording_entries.contains_key(&(scope, *user_id))
    }

    /// Removes expired typing and recording indicators older than [`TYPING_INDICATOR_TTL`].
    pub fn prune(&mut self) {
        self.prune_at(Instant::now());
    }

    /// Removes typing and recording indicators older than [`TYPING_INDICATOR_TTL`] relative to
    /// `now`.
    pub fn prune_at(&mut self, now: Instant) {
        self.entries
            .retain(|_, seen_at| now.saturating_duration_since(*seen_at) < TYPING_INDICATOR_TTL);
        self.recording_entries
            .retain(|_, seen_at| now.saturating_duration_since(*seen_at) < TYPING_INDICATOR_TTL);
        self.last_sent
            .retain(|_, sent_at| now.saturating_duration_since(*sent_at) < TYPING_SEND_THROTTLE);
    }

    /// Returns `true` if enough time has passed to broadcast another `client-user_typing` event
    /// for `scope`.
    pub fn should_emit(&mut self, scope: TypingScope) -> bool {
        self.should_emit_at(scope, Instant::now())
    }

    /// Deterministic variant of [`Self::should_emit`] evaluated at `now`.
    pub fn should_emit_at(&mut self, scope: TypingScope, now: Instant) -> bool {
        if self
            .last_sent
            .get(&scope)
            .is_some_and(|prev| now.saturating_duration_since(*prev) < TYPING_SEND_THROTTLE)
        {
            return false;
        }
        self.last_sent.insert(scope, now);
        true
    }

    /// Returns a locale-agnostic summary of who is currently typing in `scope`, resolving names from `users`.
    #[must_use]
    pub fn indicator<S: BuildHasher>(
        &self,
        scope: TypingScope,
        users: &HashMap<Uuid, User, S>,
    ) -> Option<TypingIndicator> {
        self.indicator_at(scope, users, Instant::now())
    }

    /// Deterministic variant of [`Self::indicator`] evaluated at `now`.
    #[must_use]
    pub fn indicator_at<S: BuildHasher>(
        &self,
        scope: TypingScope,
        users: &HashMap<Uuid, User, S>,
        now: Instant,
    ) -> Option<TypingIndicator> {
        summarize_indicator(&self.entries, scope, users, now)
    }

    /// Returns a locale-agnostic summary of who is currently recording a voice message in `scope`,
    /// resolving names from `users`.
    #[must_use]
    pub fn recording_indicator<S: BuildHasher>(
        &self,
        scope: TypingScope,
        users: &HashMap<Uuid, User, S>,
    ) -> Option<TypingIndicator> {
        if self.recording_entries.is_empty() {
            return None;
        }
        summarize_indicator(&self.recording_entries, scope, users, Instant::now())
    }

    /// Deterministic variant of [`Self::recording_indicator`] evaluated at `now`.
    #[must_use]
    pub fn recording_indicator_at<S: BuildHasher>(
        &self,
        scope: TypingScope,
        users: &HashMap<Uuid, User, S>,
        now: Instant,
    ) -> Option<TypingIndicator> {
        if self.recording_entries.is_empty() {
            return None;
        }
        summarize_indicator(&self.recording_entries, scope, users, now)
    }
}

fn summarize_indicator<S: BuildHasher>(
    entries: &HashMap<(TypingScope, Uuid), Instant>,
    scope: TypingScope,
    users: &HashMap<Uuid, User, S>,
    now: Instant,
) -> Option<TypingIndicator> {
    let mut names: Vec<Option<String>> = entries
        .iter()
        .filter(|((entry_scope, _), seen_at)| {
            *entry_scope == scope && now.saturating_duration_since(**seen_at) < TYPING_INDICATOR_TTL
        })
        .map(|((_, uid), _)| users.get(uid).map(|u| u.display_label().to_owned()))
        .collect();
    names.sort();
    names.dedup();

    match names.as_slice() {
        [] => None,
        [one] => Some(TypingIndicator::Single(one.clone())),
        [first, second] => Some(TypingIndicator::Pair(first.clone(), second.clone())),
        many => Some(TypingIndicator::Many(many.len())),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        time::{Duration, Instant},
    };

    use kerm_chat_api::models::user::User;
    use uuid::Uuid;

    use super::{
        TYPING_INDICATOR_TTL, TYPING_SEND_THROTTLE, TypingIndicator, TypingScope, TypingTracker,
    };

    fn sample_user(id: u128, username: &str) -> User {
        User {
            id: Uuid::from_u128(id),
            user_id: None,
            username: username.to_owned(),
            first_name: None,
            last_name: None,
            nickname: None,
            is_bot: false,
            delete_at: 0,
            public_picture_url: None,
        }
    }

    #[test]
    fn tracker_records_prunes_and_summarizes_indicators() {
        let mut tracker = TypingTracker::new();
        let t0 = Instant::now();
        let ch = Uuid::from_u128(100);
        let scope = TypingScope::channel(ch);
        let alice = sample_user(1, "alice");
        let bob = sample_user(2, "bob");
        let carol = sample_user(3, "carol");
        let mut users = HashMap::new();
        users.insert(alice.id, alice.clone());
        users.insert(bob.id, bob.clone());
        users.insert(carol.id, carol.clone());

        assert_eq!(tracker.indicator_at(scope, &users, t0), None);
        tracker.record_at(scope, alice.id, t0);
        assert_eq!(
            tracker.indicator_at(scope, &users, t0 + Duration::from_secs(1)),
            Some(TypingIndicator::Single(Some("alice".to_owned())))
        );

        tracker.record_at(scope, bob.id, t0 + Duration::from_secs(2));
        assert_eq!(
            tracker.indicator_at(scope, &users, t0 + Duration::from_secs(2)),
            Some(TypingIndicator::Pair(
                Some("alice".to_owned()),
                Some("bob".to_owned())
            ))
        );

        tracker.record_at(scope, carol.id, t0 + Duration::from_secs(3));
        assert_eq!(
            tracker.indicator_at(scope, &users, t0 + Duration::from_secs(3)),
            Some(TypingIndicator::Many(3))
        );

        tracker.prune_at(t0 + TYPING_INDICATOR_TTL + Duration::from_secs(1));
        assert!(!tracker.contains(scope, &alice.id));
        assert!(tracker.contains(scope, &bob.id));
        assert!(tracker.contains(scope, &carol.id));
    }

    #[test]
    fn tracker_isolates_channel_and_thread_scopes() {
        let mut tracker = TypingTracker::new();
        let t0 = Instant::now();
        let ch = Uuid::from_u128(100);
        let root_a = Uuid::from_u128(201);
        let root_b = Uuid::from_u128(202);
        let alice = sample_user(1, "alice");
        let bob = sample_user(2, "bob");
        let mut users = HashMap::new();
        users.insert(alice.id, alice.clone());
        users.insert(bob.id, bob.clone());

        let ch_scope = TypingScope::channel(ch);
        let thread_a = TypingScope::thread(ch, root_a);
        let thread_b = TypingScope::thread(ch, root_b);

        tracker.record_at(thread_a, alice.id, t0);
        tracker.record_at(ch_scope, bob.id, t0);

        assert_eq!(
            tracker.indicator_at(ch_scope, &users, t0),
            Some(TypingIndicator::Single(Some("bob".to_owned())))
        );
        assert_eq!(
            tracker.indicator_at(thread_a, &users, t0),
            Some(TypingIndicator::Single(Some("alice".to_owned())))
        );
        assert_eq!(tracker.indicator_at(thread_b, &users, t0), None);
    }

    #[test]
    fn tracker_throttles_local_typing_emissions_per_scope() {
        let mut tracker = TypingTracker::new();
        let t0 = Instant::now();
        let ch = Uuid::from_u128(100);
        let ch_scope = TypingScope::channel(ch);
        let thread_scope = TypingScope::thread(ch, Uuid::from_u128(200));

        assert!(tracker.should_emit_at(ch_scope, t0));
        assert!(!tracker.should_emit_at(ch_scope, t0 + Duration::from_secs(1)));
        // Switching to a thread scope immediately allows emitting in that scope.
        assert!(tracker.should_emit_at(thread_scope, t0 + Duration::from_secs(1)));
        assert!(!tracker.should_emit_at(thread_scope, t0 + Duration::from_secs(2)));
        assert!(!tracker.should_emit_at(ch_scope, t0 + Duration::from_millis(3_999)));
        assert!(tracker.should_emit_at(ch_scope, t0 + TYPING_SEND_THROTTLE));
    }

    #[test]
    fn tracker_tracks_recording_indicators_with_ttl_scope_isolation_and_clear() {
        let mut tracker = TypingTracker::new();
        let t0 = Instant::now();
        let ch = Uuid::from_u128(100);
        let ch_scope = TypingScope::channel(ch);
        let thread_scope = TypingScope::thread(ch, Uuid::from_u128(200));
        let alice = sample_user(1, "alice");
        let bob = sample_user(2, "bob");
        let mut users = HashMap::new();
        users.insert(alice.id, alice.clone());
        users.insert(bob.id, bob.clone());

        tracker.record_recording_at(ch_scope, alice.id, t0);
        tracker.record_at(ch_scope, bob.id, t0);
        assert!(!tracker.is_empty());
        assert_eq!(tracker.len(), 2);
        assert!(tracker.contains_recording(ch_scope, &alice.id));
        assert!(!tracker.contains(ch_scope, &alice.id));
        assert_eq!(
            tracker.recording_indicator_at(ch_scope, &users, t0 + Duration::from_secs(1)),
            Some(TypingIndicator::Single(Some("alice".to_owned())))
        );
        assert_eq!(
            tracker.indicator_at(ch_scope, &users, t0 + Duration::from_secs(1)),
            Some(TypingIndicator::Single(Some("bob".to_owned())))
        );
        assert_eq!(
            tracker.recording_indicator_at(thread_scope, &users, t0),
            None
        );

        tracker.record_recording_at(thread_scope, bob.id, t0 + Duration::from_secs(2));
        tracker.prune_at(t0 + TYPING_INDICATOR_TTL + Duration::from_secs(1));
        assert!(!tracker.contains_recording(ch_scope, &alice.id));
        assert!(tracker.contains_recording(thread_scope, &bob.id));

        tracker.clear();
        assert!(tracker.is_empty());
        assert_eq!(tracker.len(), 0);
    }
}
