//! Post selection, viewport scrolling, deletion cleanup, and reaction helpers on [`AppState`].

use kerm_chat_api::models::post::{Post, Reaction};
use uuid::Uuid;

use super::AppState;

impl AppState {
    /// Moves message selection by `delta` (`-1` older, `+1` newer) across non-system posts.
    pub(crate) fn move_selected_post(&mut self, delta: isize) {
        self.stream.move_selection(delta);
    }

    /// Adjusts `scroll_from_bottom` just enough to keep the selected post visible in the viewport.
    pub(crate) fn ensure_selected_post_visible(&mut self) {
        let view_h = self.layout.get().messages_stream.height;
        self.stream.ensure_selection_visible(view_h);
    }

    /// Selects the post rendered at terminal row `screen_y`, returning `true` if one matched.
    pub(crate) fn select_post_at_screen_row(&mut self, screen_y: u16) -> bool {
        let regions = self.layout.get();
        self.stream.select_at_screen_row(
            screen_y,
            regions.messages_stream.y,
            regions.stream_top_line,
        )
    }

    /// Moves selection in the open thread stream by `delta` and keeps it visible.
    pub(crate) fn move_selected_thread_post(&mut self, delta: isize) {
        let view_h = self.layout.get().thread_stream.height;
        if let Some(thread) = self.thread.as_deref_mut() {
            thread.stream.move_selection(delta);
            thread.stream.ensure_selection_visible(view_h);
        }
    }

    /// Selects the thread post rendered at terminal row `screen_y`.
    pub(crate) fn select_thread_post_at_screen_row(&mut self, screen_y: u16) -> bool {
        let regions = self.layout.get();
        self.thread.as_deref_mut().is_some_and(|thread| {
            thread.stream.select_at_screen_row(
                screen_y,
                regions.thread_stream.y,
                regions.thread_stream_top_line,
            )
        })
    }

    /// Scrolls the open thread message stream up (older) by `lines`.
    pub(crate) fn scroll_thread_up(&mut self, lines: u16) {
        if let Some(thread) = self.thread.as_deref_mut() {
            thread.stream.scroll_up(lines);
        }
    }

    /// Scrolls the open thread message stream down (newer) by `lines`.
    pub(crate) fn scroll_thread_down(&mut self, lines: u16) {
        if let Some(thread) = self.thread.as_deref_mut() {
            thread.stream.scroll_down(lines);
        }
    }

    /// Jumps the open thread message stream to the latest reply at the bottom.
    pub(crate) fn scroll_thread_to_bottom(&mut self) {
        if let Some(thread) = self.thread.as_deref_mut() {
            thread.stream.scroll_to_bottom();
        }
    }

    /// Returns the currently selected non-system post in the channel or thread stream, if any.
    #[must_use]
    pub(crate) fn selected_post(&self, in_thread: bool) -> Option<&Post> {
        self.stream_ref(in_thread)?.selected_post()
    }

    /// Returns the latest non-system post in the active channel authored by `me`.
    #[must_use]
    pub(crate) fn latest_own_post(&self) -> Option<&Post> {
        let me_id = self.me.as_ref()?.id;
        self.stream.latest_own_post(me_id)
    }

    /// Removes `post_id` from the active channel and open thread, clearing dangling selection/edit.
    pub(crate) fn remove_post_by_id(&mut self, post_id: Uuid) {
        let removed_channel = self.stream.remove_post(post_id);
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
                self.sync_open_thread_reply_count();
            }
        }
        if !removed_channel {
            self.stream.bump_revision();
        }
    }

    /// Returns all emoji shortcodes `me` has currently reacted with on `post_id` (channel or thread).
    #[must_use]
    pub(crate) fn my_reaction_names(&self, post_id: Uuid) -> Vec<String> {
        let Some(me_id) = self.me.as_ref().map(|m| m.id) else {
            return Vec::new();
        };
        self.stream
            .my_reaction_names(post_id, me_id)
            .or_else(|| {
                self.thread
                    .as_deref()
                    .and_then(|t| t.stream.my_reaction_names(post_id, me_id))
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
        self.stream.apply_reaction_added(reaction);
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
        self.stream
            .apply_reaction_removed(post_id, user_id, emoji_name);
        if let Some(thread) = self.thread.as_deref_mut() {
            thread
                .stream
                .apply_reaction_removed(post_id, user_id, emoji_name);
        }
    }
}
