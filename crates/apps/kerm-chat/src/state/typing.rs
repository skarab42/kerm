//! Typing indicator delegation on [`AppState`] backed by [`kerm_chat_core::typing::TypingTracker`].

pub(crate) use kerm_chat_core::typing::TypingIndicator;
use uuid::Uuid;

use super::AppState;

impl AppState {
    /// Records that `user_id` is currently typing in the active channel.
    pub(crate) fn record_typing(&mut self, channel_id: Uuid, user_id: Uuid) {
        if self.active_channel_id != Some(channel_id) {
            return;
        }
        if self.me.as_ref().is_some_and(|me| me.id == user_id) {
            return;
        }
        self.typing.record(user_id);
    }

    /// Removes expired typing indicators older than `TYPING_INDICATOR_TTL`.
    pub(crate) fn prune_expired_typing(&mut self) {
        self.typing.prune();
    }

    /// Returns `true` if enough time has passed to broadcast another `client-user_typing` event.
    pub(crate) fn should_emit_local_typing(&mut self) -> bool {
        self.typing.should_emit()
    }

    /// Returns a locale-agnostic summary of who is currently typing in the active channel.
    #[must_use]
    pub(crate) fn typing_indicator(&self) -> Option<TypingIndicator> {
        self.typing.indicator(&self.users)
    }
}
