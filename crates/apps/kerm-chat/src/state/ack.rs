//! Post acknowledgement state lookup and optimistic buffer update helpers on [`AppState`].

use std::collections::HashSet;

use kerm_chat_api::models::post::{Post, PostAcknowledgement};
use kerm_chat_core::messages::sort_acknowledgements;
use uuid::Uuid;

use super::AppState;

impl AppState {
    /// Looks up `post_id` across the active channel stream and open thread stream.
    #[must_use]
    pub(crate) fn find_post_by_id(&self, post_id: Uuid) -> Option<&Post> {
        self.stream
            .buffer
            .posts
            .iter()
            .find(|p| p.id == post_id)
            .or_else(|| {
                self.thread
                    .as_deref()
                    .and_then(|t| t.stream.buffer.posts.iter().find(|p| p.id == post_id))
            })
    }

    /// Applies an added/updated [`PostAcknowledgement`] across both the active channel and open
    /// thread buffers, bumping stream render revisions only for buffers that changed.
    pub(crate) fn apply_acknowledgement_added_local(&mut self, ack: &PostAcknowledgement) -> bool {
        let main_changed = self.stream.buffer.apply_acknowledgement_added(ack);
        if main_changed {
            self.stream.bump_revision();
        }
        let thread_changed = self.thread.as_deref_mut().is_some_and(|thread| {
            let changed = thread.stream.buffer.apply_acknowledgement_added(ack);
            if changed {
                thread.stream.bump_revision();
            }
            changed
        });
        main_changed || thread_changed
    }

    /// Removes `user_id`'s acknowledgement from `post_id` across both the active channel and open
    /// thread buffers, bumping stream render revisions only for buffers that changed.
    pub(crate) fn apply_acknowledgement_removed_local(
        &mut self,
        post_id: Uuid,
        user_id: Uuid,
    ) -> bool {
        let main_changed = self
            .stream
            .buffer
            .apply_acknowledgement_removed(post_id, user_id);
        if main_changed {
            self.stream.bump_revision();
        }
        let thread_changed = self.thread.as_deref_mut().is_some_and(|thread| {
            let changed = thread
                .stream
                .buffer
                .apply_acknowledgement_removed(post_id, user_id);
            if changed {
                thread.stream.bump_revision();
            }
            changed
        });
        main_changed || thread_changed
    }

    /// Returns acknowledgements for `post_id` sorted deterministically by `(acknowledged_at, user_id)`.
    #[must_use]
    pub(crate) fn sorted_acknowledgements_for_post(
        &self,
        post_id: Uuid,
    ) -> Vec<PostAcknowledgement> {
        let Some(post) = self.find_post_by_id(post_id) else {
            return Vec::new();
        };
        let mut acks = post.acknowledgements().to_vec();
        sort_acknowledgements(&mut acks);
        acks
    }

    /// Returns unique acknowledger user IDs for `post_id` not yet cached in `self.users` or `self.me`.
    #[must_use]
    pub(crate) fn missing_acknowledger_user_ids(&self, post_id: Uuid) -> Vec<Uuid> {
        let Some(post) = self.find_post_by_id(post_id) else {
            return Vec::new();
        };
        let me_id = self.me.as_ref().map(|m| m.id);
        let mut seen = HashSet::new();
        post.acknowledgements()
            .iter()
            .map(|a| a.user_id)
            .filter(|id| !self.users.contains_key(id) && me_id != Some(*id) && seen.insert(*id))
            .collect()
    }
}
