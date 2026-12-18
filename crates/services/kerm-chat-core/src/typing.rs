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

/// Minimum interval between outgoing `client-user_typing` broadcasts.
pub const TYPING_SEND_THROTTLE: Duration = Duration::from_secs(4);

/// Tracks active remote typing indicators and outgoing typing broadcast throttling.
#[derive(Debug, Default)]
pub struct TypingTracker {
    users: HashMap<Uuid, Instant>,
    last_sent: Option<Instant>,
}

impl TypingTracker {
    /// Creates an empty [`TypingTracker`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records that `user_id` is currently typing.
    pub fn record(&mut self, user_id: Uuid) {
        self.record_at(user_id, Instant::now());
    }

    /// Records that `user_id` was seen typing at `now`.
    pub fn record_at(&mut self, user_id: Uuid, now: Instant) {
        self.users.insert(user_id, now);
    }

    /// Clears all tracked remote typing indicators (for example on channel switch or disconnect).
    pub fn clear(&mut self) {
        self.users.clear();
    }

    /// Returns `true` when no remote users are currently tracked as typing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.users.is_empty()
    }

    /// Returns the number of tracked remote typing entries (before pruning).
    #[must_use]
    pub fn len(&self) -> usize {
        self.users.len()
    }

    /// Returns `true` when `user_id` is currently present in the typing table.
    #[must_use]
    pub fn contains(&self, user_id: &Uuid) -> bool {
        self.users.contains_key(user_id)
    }

    /// Removes expired typing indicators older than [`TYPING_INDICATOR_TTL`].
    pub fn prune(&mut self) {
        self.prune_at(Instant::now());
    }

    /// Removes typing indicators older than [`TYPING_INDICATOR_TTL`] relative to `now`.
    pub fn prune_at(&mut self, now: Instant) {
        self.users
            .retain(|_, seen_at| now.saturating_duration_since(*seen_at) < TYPING_INDICATOR_TTL);
    }

    /// Returns `true` if enough time has passed to broadcast another `client-user_typing` event.
    pub fn should_emit(&mut self) -> bool {
        self.should_emit_at(Instant::now())
    }

    /// Deterministic variant of [`Self::should_emit`] evaluated at `now`.
    pub fn should_emit_at(&mut self, now: Instant) -> bool {
        if self
            .last_sent
            .is_some_and(|prev| now.saturating_duration_since(prev) < TYPING_SEND_THROTTLE)
        {
            return false;
        }
        self.last_sent = Some(now);
        true
    }

    /// Returns a locale-agnostic summary of who is currently typing, resolving names from `users`.
    #[must_use]
    pub fn indicator<S: BuildHasher>(
        &self,
        users: &HashMap<Uuid, User, S>,
    ) -> Option<TypingIndicator> {
        self.indicator_at(users, Instant::now())
    }

    /// Deterministic variant of [`Self::indicator`] evaluated at `now`.
    #[must_use]
    pub fn indicator_at<S: BuildHasher>(
        &self,
        users: &HashMap<Uuid, User, S>,
        now: Instant,
    ) -> Option<TypingIndicator> {
        let mut names: Vec<Option<String>> = self
            .users
            .iter()
            .filter(|(_, seen_at)| now.saturating_duration_since(**seen_at) < TYPING_INDICATOR_TTL)
            .map(|(uid, _)| users.get(uid).map(|u| u.display_label().to_owned()))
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
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        time::{Duration, Instant},
    };

    use kerm_chat_api::models::user::User;
    use uuid::Uuid;

    use super::{TYPING_INDICATOR_TTL, TYPING_SEND_THROTTLE, TypingIndicator, TypingTracker};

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
        let alice = sample_user(1, "alice");
        let bob = sample_user(2, "bob");
        let carol = sample_user(3, "carol");
        let mut users = HashMap::new();
        users.insert(alice.id, alice.clone());
        users.insert(bob.id, bob.clone());
        users.insert(carol.id, carol.clone());

        assert_eq!(tracker.indicator_at(&users, t0), None);
        tracker.record_at(alice.id, t0);
        assert_eq!(
            tracker.indicator_at(&users, t0 + Duration::from_secs(1)),
            Some(TypingIndicator::Single(Some("alice".to_owned())))
        );

        tracker.record_at(bob.id, t0 + Duration::from_secs(2));
        assert_eq!(
            tracker.indicator_at(&users, t0 + Duration::from_secs(2)),
            Some(TypingIndicator::Pair(
                Some("alice".to_owned()),
                Some("bob".to_owned())
            ))
        );

        tracker.record_at(carol.id, t0 + Duration::from_secs(3));
        assert_eq!(
            tracker.indicator_at(&users, t0 + Duration::from_secs(3)),
            Some(TypingIndicator::Many(3))
        );

        tracker.prune_at(t0 + TYPING_INDICATOR_TTL + Duration::from_secs(1));
        assert!(!tracker.contains(&alice.id));
        assert!(tracker.contains(&bob.id));
        assert!(tracker.contains(&carol.id));
    }

    #[test]
    fn tracker_throttles_local_typing_emissions() {
        let mut tracker = TypingTracker::new();
        let t0 = Instant::now();
        assert!(tracker.should_emit_at(t0));
        assert!(!tracker.should_emit_at(t0 + Duration::from_secs(1)));
        assert!(!tracker.should_emit_at(t0 + Duration::from_millis(3_999)));
        assert!(tracker.should_emit_at(t0 + TYPING_SEND_THROTTLE));
    }
}
