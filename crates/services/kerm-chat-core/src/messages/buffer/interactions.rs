//! Reaction and acknowledgement mutations on [`PostBuffer`].

use kerm_chat_api::models::post::{PostAcknowledgement, PostMetadata, Reaction};
use uuid::Uuid;

use super::PostBuffer;

impl PostBuffer {
    /// Returns all unique emoji shortcodes `me_id` reacted with on `post_id` if present.
    #[must_use]
    pub fn my_reaction_names(&self, post_id: Uuid, me_id: Uuid) -> Option<Vec<String>> {
        let post = self.posts.iter().find(|p| p.id == post_id)?;
        let mut names = Vec::new();
        for react in post.metadata.iter().flat_map(|m| &m.reactions) {
            if react.user_id == me_id && !names.contains(&react.emoji_name) {
                names.push(react.emoji_name.clone());
            }
        }
        Some(names)
    }

    /// Appends `reaction` to its matching post (deduplicated), returning `true` if added.
    pub fn apply_reaction_added(&mut self, reaction: &Reaction) -> bool {
        let Some(post) = self.posts.iter_mut().find(|p| p.id == reaction.post_id) else {
            return false;
        };
        let meta = post.metadata.get_or_insert_with(PostMetadata::default);
        if meta
            .reactions
            .iter()
            .any(|r| r.user_id == reaction.user_id && r.emoji_name == reaction.emoji_name)
        {
            return false;
        }
        meta.reactions.push(reaction.clone());
        true
    }

    /// Removes a reaction matching `(post_id, user_id, emoji_name)`, returning `true` if removed.
    pub fn apply_reaction_removed(
        &mut self,
        post_id: Uuid,
        user_id: Uuid,
        emoji_name: &str,
    ) -> bool {
        let Some(meta) = self
            .posts
            .iter_mut()
            .find(|p| p.id == post_id)
            .and_then(|p| p.metadata.as_mut())
        else {
            return false;
        };
        let before = meta.reactions.len();
        meta.reactions
            .retain(|r| !(r.user_id == user_id && r.emoji_name == emoji_name));
        meta.reactions.len() != before
    }

    /// Inserts or updates `ack` (deduplicated by `user_id`) on its matching post, returning
    /// `true` when the buffer changed.
    pub fn apply_acknowledgement_added(&mut self, ack: &PostAcknowledgement) -> bool {
        let Some(post) = self.posts.iter_mut().find(|p| p.id == ack.post_id) else {
            return false;
        };
        let meta = post.metadata.get_or_insert_with(PostMetadata::default);
        if let Some(existing) = meta
            .acknowledgements
            .iter_mut()
            .find(|a| a.user_id == ack.user_id)
        {
            if existing.acknowledged_at == ack.acknowledged_at {
                return false;
            }
            existing.acknowledged_at = ack.acknowledged_at;
            return true;
        }
        meta.acknowledgements.push(ack.clone());
        true
    }

    /// Removes `user_id`'s acknowledgement from `post_id`, returning `true` if removed.
    pub fn apply_acknowledgement_removed(&mut self, post_id: Uuid, user_id: Uuid) -> bool {
        let Some(meta) = self
            .posts
            .iter_mut()
            .find(|p| p.id == post_id)
            .and_then(|p| p.metadata.as_mut())
        else {
            return false;
        };
        let before = meta.acknowledgements.len();
        meta.acknowledgements.retain(|a| a.user_id != user_id);
        meta.acknowledgements.len() != before
    }
}
