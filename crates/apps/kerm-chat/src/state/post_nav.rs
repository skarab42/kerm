//! Post selection, viewport scrolling, deletion cleanup, and reaction helpers on [`AppState`].

use kerm_chat_api::models::post::{Post, Reaction};
use uuid::Uuid;

use super::{AppState, MessageRenderCache, MessageStreamState, posts::is_deleted_post};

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

    /// Returns the latest non-system post in the active channel authored by `me`.
    #[must_use]
    pub(crate) fn latest_own_post(&self) -> Option<&Post> {
        let me_id = self.me.as_ref()?.id;
        self.stream.latest_own_post(me_id)
    }

    /// Updates an already-loaded post in-place in the active channel and/or open thread
    /// without injecting out-of-window posts or shifting viewport scroll positions.
    pub(crate) fn apply_realtime_post_edit(&mut self, post: &Post) {
        if self.active_channel_id != Some(post.channel_id) {
            return;
        }
        if is_deleted_post(post) {
            self.remove_post_by_id(post.id);
            return;
        }
        if let Some(existing) = self.stream.posts.iter_mut().find(|p| p.id == post.id) {
            merge_edited_post(existing, post.clone());
            self.stream.bump_revision();
        }
        if let Some(thread) = self.thread.as_deref_mut()
            && thread.channel_id == post.channel_id
            && let Some(existing) = thread.stream.posts.iter_mut().find(|p| p.id == post.id)
        {
            merge_edited_post(existing, post.clone());
            thread.stream.bump_revision();
        }
    }

    /// Removes `post_id` from the active channel and open thread, clearing dangling selection/edit.
    pub(crate) fn remove_post_by_id(&mut self, post_id: Uuid) {
        let removed_channel = self.stream.remove_post(post_id);
        if removed_channel {
            self.sync_channel_post_cursors(post_id);
        }
        if let Some(editing) = self.editing_post
            && editing.post_id == post_id
        {
            self.exit_edit_mode(editing.in_thread);
        }
        self.remove_open_thread_post(post_id);
        if !removed_channel {
            self.stream.bump_revision();
        }
    }

    fn sync_channel_post_cursors(&mut self, removed_id: Uuid) {
        if self.oldest_post_id == Some(removed_id) {
            self.oldest_post_id = self.stream.posts.first().map(|p| p.id);
        }
        if self.newest_post_id == Some(removed_id) {
            self.newest_post_id = self.stream.posts.last().map(|p| p.id);
        }
    }

    fn remove_open_thread_post(&mut self, post_id: Uuid) {
        let Some(thread) = self.thread.as_deref_mut() else {
            return;
        };
        if thread.root_post_id == post_id {
            self.close_thread();
            return;
        }
        if thread.stream.remove_post(post_id) {
            if thread.oldest_reply_id == Some(post_id) {
                let root_id = thread.root_post_id;
                thread.oldest_reply_id = thread
                    .stream
                    .posts
                    .iter()
                    .find(|p| p.id != root_id)
                    .map(|p| p.id);
            }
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

/// Computes the next selected non-system post ID when moving by `delta`.
pub(super) fn next_selected_post_id(
    posts: &[Post],
    current: Option<Uuid>,
    delta: isize,
) -> Option<Uuid> {
    let ids: Vec<Uuid> = posts
        .iter()
        .filter(|post| !post.is_system())
        .map(|post| post.id)
        .collect();
    if ids.is_empty() {
        return None;
    }
    let next_idx = current
        .and_then(|id| ids.iter().position(|&p| p == id))
        .map_or_else(
            || ids.len() - 1,
            |idx| {
                let target = idx.cast_signed() + delta;
                usize::try_from(target.clamp(0, (ids.len() - 1).cast_signed())).unwrap_or(0)
            },
        );
    Some(ids[next_idx])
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
        end_line.saturating_sub(view_h)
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

fn merge_edited_post(existing: &mut Post, mut incoming: Post) {
    if incoming.reply_count == 0 {
        incoming.reply_count = existing.reply_count;
    }
    if incoming.last_reply_at.is_none() {
        incoming.last_reply_at = existing.last_reply_at;
    }
    preserve_missing_metadata(existing, &mut incoming);
    *existing = incoming;
}

fn preserve_missing_metadata(existing: &mut Post, incoming: &mut Post) {
    match (&mut incoming.metadata, &mut existing.metadata) {
        (None, Some(_)) => incoming.metadata = existing.metadata.take(),
        (Some(in_meta), Some(ex_meta)) => {
            if in_meta.reactions.is_empty() && !ex_meta.reactions.is_empty() {
                in_meta.reactions = std::mem::take(&mut ex_meta.reactions);
            }
            if in_meta.files.is_empty() && !ex_meta.files.is_empty() {
                in_meta.files = std::mem::take(&mut ex_meta.files);
            }
        }
        _ => {}
    }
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
