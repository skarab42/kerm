//! Post selection, viewport scrolling, deletion cleanup, and reaction helpers on [`AppState`].

use kerm_chat_api::models::post::{Post, Reaction};
use uuid::Uuid;

use super::{
    AppState,
    stream::{
        add_reaction_in_posts, compute_scroll_for_selection, hit_test_post, my_reactions_in_posts,
        next_selected_post_id, remove_reaction_in_posts,
    },
};

impl AppState {
    /// Moves message selection by `delta` (`-1` older, `+1` newer) across non-system posts.
    pub(crate) fn move_selected_post(&mut self, delta: isize) {
        self.selected_post_id = next_selected_post_id(&self.posts, self.selected_post_id, delta);
    }

    /// Adjusts `scroll_from_bottom` just enough to keep the selected post visible in the viewport.
    pub(crate) fn ensure_selected_post_visible(&mut self) {
        let view_h = self.layout.get().messages_stream.height;
        if let Some(next_scroll) = compute_scroll_for_selection(
            self.selected_post_id,
            &self.render_cache.borrow(),
            view_h,
            self.scroll_from_bottom,
        ) {
            self.scroll_from_bottom = next_scroll;
        }
    }

    /// Selects the post rendered at terminal row `screen_y`, returning `true` if one matched.
    pub(crate) fn select_post_at_screen_row(&mut self, screen_y: u16) -> bool {
        let regions = self.layout.get();
        if let Some(post_id) = hit_test_post(
            &self.render_cache.borrow(),
            screen_y,
            regions.messages_stream.y,
            regions.stream_top_line,
        ) {
            self.selected_post_id = Some(post_id);
            true
        } else {
            false
        }
    }

    /// Returns the currently selected post if it is a non-system post authored by `me`.
    #[must_use]
    pub(crate) fn selected_own_post(&self) -> Option<&Post> {
        let me_id = self.me.as_ref()?.id;
        let target_id = self.selected_post_id?;
        self.posts
            .iter()
            .find(|p| p.id == target_id && !p.is_system() && p.user_id == me_id)
    }

    /// Returns the latest non-system post in the active channel authored by `me`.
    #[must_use]
    pub(crate) fn latest_own_post(&self) -> Option<&Post> {
        let me_id = self.me.as_ref()?.id;
        self.posts
            .iter()
            .rev()
            .find(|p| !p.is_system() && p.user_id == me_id)
    }

    /// Removes `post_id` from the active channel and open thread, clearing dangling selection/edit.
    pub(crate) fn remove_post_by_id(&mut self, post_id: Uuid) {
        self.posts.retain(|p| p.id != post_id);
        if self.selected_post_id == Some(post_id) {
            self.selected_post_id = None;
        }
        if let Some(editing) = self.editing_post
            && editing.post_id == post_id
        {
            self.editing_post = None;
            if editing.in_thread {
                self.clear_thread_composer();
            } else {
                self.clear_composer();
            }
        }
        if let Some(thread) = self.thread.as_deref_mut() {
            if thread.root_post_id == post_id {
                self.close_thread();
            } else if thread.stream.remove_post(post_id) {
                let root_id = thread.root_post_id;
                let count = thread.reply_count();
                let is_exact = thread.pagination == super::PaginationState::Exhausted;
                self.sync_root_reply_count(root_id, count, is_exact);
            }
        }
        self.posts_revision = self.posts_revision.wrapping_add(1);
    }

    /// Returns all emoji shortcodes `me` has currently reacted with on `post_id` (channel or thread).
    #[must_use]
    pub(crate) fn my_reaction_names(&self, post_id: Uuid) -> Vec<String> {
        let Some(me_id) = self.me.as_ref().map(|m| m.id) else {
            return Vec::new();
        };
        my_reactions_in_posts(&self.posts, post_id, me_id)
            .or_else(|| {
                self.thread
                    .as_deref()
                    .and_then(|t| my_reactions_in_posts(&t.stream.posts, post_id, me_id))
            })
            .unwrap_or_default()
    }

    /// Returns `true` if `me` already has a reaction with `emoji_name` on `post_id` (channel or thread).
    #[must_use]
    pub(crate) fn has_my_reaction(&self, post_id: Uuid, emoji_name: &str) -> bool {
        self.my_reaction_names(post_id)
            .iter()
            .any(|name| name == emoji_name)
    }

    /// Appends `reaction` to its target post in both the channel stream and open thread (deduplicated).
    pub(crate) fn apply_reaction_added(&mut self, reaction: &Reaction) {
        if add_reaction_in_posts(&mut self.posts, reaction) {
            self.posts_revision = self.posts_revision.wrapping_add(1);
        }
        if let Some(thread) = self.thread.as_deref_mut() {
            thread.stream.apply_reaction_added(reaction);
        }
    }

    /// Removes a reaction matching `(post_id, user_id, emoji_name)` from channel and open thread.
    pub(crate) fn apply_reaction_removed(
        &mut self,
        post_id: Uuid,
        user_id: Uuid,
        emoji_name: &str,
    ) {
        if remove_reaction_in_posts(&mut self.posts, post_id, user_id, emoji_name) {
            self.posts_revision = self.posts_revision.wrapping_add(1);
        }
        if let Some(thread) = self.thread.as_deref_mut() {
            thread
                .stream
                .apply_reaction_removed(post_id, user_id, emoji_name);
        }
    }
}
