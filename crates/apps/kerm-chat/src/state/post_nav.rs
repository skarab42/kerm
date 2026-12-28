//! Post selection, viewport scrolling, deletion cleanup, and reaction helpers on [`AppState`].

use kerm_chat_api::models::post::{Post, Reaction};
use kerm_chat_core::messages::is_deleted_post;
use uuid::Uuid;

use super::{AppState, MessageRenderCache, MessageStreamState};

impl AppState {
    /// Returns the active channel or open thread [`MessageStreamState`].
    #[must_use]
    pub(crate) fn stream_ref(&self, in_thread: bool) -> Option<&MessageStreamState> {
        if in_thread {
            self.thread.as_deref().map(|t| &t.stream)
        } else {
            Some(&self.stream)
        }
    }

    /// Moves message selection by `delta` (`-1` older, `+1` newer) across non-system posts.
    pub(crate) fn move_selected_post(&mut self, delta: isize) {
        self.stream.move_selection(delta);
    }

    /// Adjusts `scroll_from_bottom` just enough to keep the selected post visible in the viewport.
    pub(crate) fn ensure_selected_post_visible(&self) {
        let view_h = self.layout.get().messages_stream.height;
        self.stream.ensure_selection_visible(view_h);
    }

    /// Moves selection in the open thread stream by `delta` and keeps it visible.
    pub(crate) fn move_selected_thread_post(&mut self, delta: isize) {
        let view_h = self.layout.get().thread_stream.height;
        if let Some(thread) = self.thread.as_deref_mut() {
            thread.stream.move_selection(delta);
            thread.stream.ensure_selection_visible(view_h);
        }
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

    /// Jumps the open thread message stream to the oldest loaded post at the top.
    pub(crate) fn scroll_thread_to_top(&mut self) {
        if let Some(thread) = self.thread.as_deref_mut() {
            thread.stream.scroll_to_top();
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

    /// Returns the currently selected post in the channel or thread stream including system posts.
    #[must_use]
    pub(crate) fn selected_raw_post(&self, in_thread: bool) -> Option<&Post> {
        let stream = self.stream_ref(in_thread)?;
        let id = stream.selected_post_id?;
        stream.buffer.posts.iter().find(|p| p.id == id)
    }

    /// Returns the latest editable own non-ephemeral post in the active channel (`in_thread = false`)
    /// or open thread (`in_thread = true`).
    #[must_use]
    pub(crate) fn latest_own_post(&self, in_thread: bool) -> Option<&Post> {
        let me_id = self.me.as_ref()?.id;
        self.stream_ref(in_thread)?.latest_own_post(me_id)
    }

    /// Updates an already-loaded post in-place in the active channel and/or open thread
    /// without injecting out-of-window posts or shifting viewport scroll positions.
    pub(crate) fn apply_realtime_post_edit(&mut self, post: &Post) {
        if !self.is_channel_visible(post.channel_id) {
            return;
        }
        if is_deleted_post(post) {
            self.remove_post_by_id(post.id);
            return;
        }
        if self.active_channel_id == Some(post.channel_id) && self.stream.buffer.apply_edit(post) {
            self.stream.bump_revision();
        }
        if let Some(thread) = self.thread.as_deref_mut()
            && thread.session.channel_id == post.channel_id
            && thread.stream.buffer.apply_edit(post)
        {
            thread.stream.bump_revision();
        }
    }

    /// Returns `true` if `channel_id` is either the active channel or the open thread's channel.
    #[must_use]
    pub(crate) fn is_channel_visible(&self, channel_id: Uuid) -> bool {
        self.active_channel_id == Some(channel_id)
            || self
                .thread
                .as_deref()
                .is_some_and(|t| t.session.channel_id == channel_id)
    }

    /// Removes `post_id` from the active channel and open thread, clearing dangling selection/edit.
    pub(crate) fn remove_post_by_id(&mut self, post_id: Uuid) {
        let removed_channel = self.stream.remove_post(post_id);
        if removed_channel {
            self.sync_channel_post_cursors(post_id);
        }
        self.clear_edit_if_post(post_id);
        self.remove_open_thread_post(post_id);
        if !removed_channel {
            self.stream.bump_revision();
        }
    }

    /// Removes `post_id` from the open thread only (and exits edit mode if editing that post).
    pub(crate) fn remove_open_thread_post_by_id(&mut self, post_id: Uuid) {
        self.clear_edit_if_post(post_id);
        self.remove_open_thread_post(post_id);
    }

    fn clear_edit_if_post(&mut self, post_id: Uuid) {
        if let Some(editing) = self.editing_post
            && editing.post_id == post_id
        {
            self.exit_edit_mode(editing.in_thread);
        }
    }

    fn sync_channel_post_cursors(&mut self, removed_id: Uuid) {
        if self.oldest_post_id == Some(removed_id) {
            self.oldest_post_id = self
                .stream
                .buffer
                .posts
                .iter()
                .find(|p| !p.is_ephemeral())
                .map(|p| p.id);
        }
        if self.newest_post_id == Some(removed_id) {
            self.newest_post_id = self
                .stream
                .buffer
                .posts
                .iter()
                .rev()
                .find(|p| !p.is_ephemeral())
                .map(|p| p.id);
        }
    }

    fn remove_open_thread_post(&mut self, post_id: Uuid) {
        let Some(thread) = self.thread.as_deref_mut() else {
            return;
        };
        if thread.session.root_post_id == post_id {
            self.close_thread();
            return;
        }
        if thread.stream.selected_post_id == Some(post_id) {
            thread.stream.selected_post_id = None;
        }
        thread.stream.post_scroll_x.remove(&post_id);
        thread.stream.expanded_transcripts.remove(&post_id);
        if thread
            .session
            .remove_reply(&mut thread.stream.buffer, post_id)
        {
            thread.stream.bump_revision();
            self.sync_open_thread_reply_count();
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

fn selection_scroll_span(
    selected_post_id: Option<Uuid>,
    cache: &MessageRenderCache,
    view_h: u16,
) -> Option<(u16, u16, u16)> {
    let target_id = selected_post_id?;
    if view_h == 0 {
        return None;
    }
    let span = cache.post_spans.iter().find(|s| s.post_id == target_id)?;
    let max_scroll = cache.total_lines.saturating_sub(view_h);
    Some((span.start_line, span.end_line, max_scroll))
}

/// Computes the adjusted `scroll_from_bottom` needed to keep `selected_post_id` inside `view_h`.
pub(super) fn compute_scroll_for_selection(
    selected_post_id: Option<Uuid>,
    cache: &MessageRenderCache,
    view_h: u16,
    current_scroll: u16,
) -> Option<u16> {
    let (start_line, end_line, max_scroll) =
        selection_scroll_span(selected_post_id, cache, view_h)?;
    let top = max_scroll.saturating_sub(current_scroll.min(max_scroll));
    let bottom = top.saturating_add(view_h);

    let new_top = if start_line < top {
        start_line
    } else if end_line > bottom {
        end_line.saturating_sub(view_h).min(start_line)
    } else {
        return None;
    };
    Some(max_scroll.saturating_sub(new_top.min(max_scroll)))
}

/// Computes `scroll_from_bottom` centering `selected_post_id` inside `view_h` (used after jump).
pub(super) fn compute_center_scroll_for_selection(
    selected_post_id: Option<Uuid>,
    cache: &MessageRenderCache,
    view_h: u16,
) -> Option<u16> {
    let (start_line, end_line, max_scroll) =
        selection_scroll_span(selected_post_id, cache, view_h)?;
    let span_h = end_line.saturating_sub(start_line);
    let pad = view_h.saturating_sub(span_h) / 2;
    let new_top = start_line.saturating_sub(pad).min(max_scroll);
    Some(max_scroll.saturating_sub(new_top))
}

impl AppState {
    /// Allocates a new monotonic request ID for channel post loads.
    pub(crate) const fn next_posts_request_id(&mut self) -> u64 {
        self.posts_request_id = self.posts_request_id.wrapping_add(1);
        self.posts_request_id
    }

    /// Allocates a new monotonic request ID for upward pagination (`before`) loads.
    pub(crate) const fn next_older_posts_request_id(&mut self) -> u64 {
        self.older_posts_request_id = self.older_posts_request_id.wrapping_add(1);
        self.older_posts_request_id
    }

    /// Allocates a new monotonic request ID for downward pagination (`after`) loads.
    pub(crate) const fn next_newer_posts_request_id(&mut self) -> u64 {
        self.newer_posts_request_id = self.newer_posts_request_id.wrapping_add(1);
        self.newer_posts_request_id
    }

    /// Returns `true` while viewing a historical `around` window detached from the live tail.
    #[must_use]
    pub(crate) const fn is_detached_from_live_tail(&self) -> bool {
        !matches!(self.newer_pagination, super::PaginationState::Exhausted)
    }
}
