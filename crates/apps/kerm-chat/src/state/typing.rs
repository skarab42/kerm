//! Typing indicator delegation on [`AppState`] backed by [`kerm_chat_core::typing::TypingTracker`].

pub(crate) use kerm_chat_core::typing::{TypingIndicator, TypingScope};
use uuid::Uuid;

use super::AppState;

impl AppState {
    /// Records that `user_id` is currently typing in `channel_id` (optionally scoped to `parent_id`).
    pub(crate) fn record_typing(
        &mut self,
        channel_id: Uuid,
        parent_id: Option<Uuid>,
        user_id: Uuid,
    ) {
        let matches_active = self.active_channel_id == Some(channel_id);
        let matches_thread = self
            .thread
            .as_deref()
            .is_some_and(|t| t.session.channel_id == channel_id);
        if !matches_active && !matches_thread {
            return;
        }
        if self.me.as_ref().is_some_and(|me| me.id == user_id) {
            return;
        }
        self.typing.record(
            TypingScope {
                channel_id,
                parent_id,
            },
            user_id,
        );
    }

    /// Removes expired typing indicators older than `TYPING_INDICATOR_TTL`.
    pub(crate) fn prune_expired_typing(&mut self) {
        self.typing.prune();
    }

    /// Returns `true` if enough time has passed to broadcast another `client-user_typing` event
    /// for `scope`.
    pub(crate) fn should_emit_local_typing(&mut self, scope: TypingScope) -> bool {
        self.typing.should_emit(scope)
    }

    /// Returns a locale-agnostic summary of who is currently typing in the active channel
    /// (excluding thread-scoped typing).
    #[must_use]
    pub(crate) fn typing_indicator(&self) -> Option<TypingIndicator> {
        let channel_id = self.active_channel_id?;
        self.typing
            .indicator(TypingScope::channel(channel_id), &self.users)
    }

    /// Returns a locale-agnostic summary of who is currently typing in the given thread.
    #[must_use]
    pub(crate) fn thread_typing_indicator(
        &self,
        channel_id: Uuid,
        root_post_id: Uuid,
    ) -> Option<TypingIndicator> {
        self.typing
            .indicator(TypingScope::thread(channel_id, root_post_id), &self.users)
    }
}
