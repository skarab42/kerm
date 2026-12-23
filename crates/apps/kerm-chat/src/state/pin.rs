//! Optimistic post pin/unpin state helpers and fenced failure rollback on [`AppState`].

use uuid::Uuid;

use super::AppState;

impl AppState {
    /// Allocates a new monotonic request ID for channel Pinned Posts modal loads.
    pub(crate) const fn next_pinned_modal_request_id(&mut self) -> u64 {
        self.pinned_modal_request_id = self.pinned_modal_request_id.wrapping_add(1);
        self.pinned_modal_request_id
    }

    /// Updates `is_pinned` for `post_id` in both the channel and open thread streams, bumping
    /// render revisions only for buffers that actually changed.
    pub(crate) fn set_post_pinned_local(&mut self, post_id: Uuid, pinned: bool) {
        if self.stream.buffer.set_pinned(post_id, pinned) {
            self.stream.bump_revision();
        }
        if let Some(thread) = self.thread.as_deref_mut()
            && thread.stream.buffer.set_pinned(post_id, pinned)
        {
            thread.stream.bump_revision();
        }
    }

    /// Rolls back an optimistic pin/unpin toggle on API failure and surfaces an error banner.
    ///
    /// Returns `Some(previous_pinned)` if the failure matched the active fence and was rolled
    /// back, or `None` if it belonged to an older workspace generation or was superseded by a
    /// newer toggle for the same post.
    pub(crate) fn apply_set_pinned_failed(
        &mut self,
        (generation, request_id): (u64, u64),
        post_id: Uuid,
        message: String,
    ) -> Option<bool> {
        if generation != self.workspace_generation {
            return None;
        }
        let previous_pinned = self.pin_requests.take_rollback(&post_id, request_id)?;
        self.set_post_pinned_local(post_id, previous_pinned);
        self.set_error(message);
        Some(previous_pinned)
    }
}
