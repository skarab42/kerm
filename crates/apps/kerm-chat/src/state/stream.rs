//! Reusable message-stream state and selection/reaction/hit-test helpers shared by channel & thread streams.

mod hscroll;
#[cfg(test)]
mod tests;

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
};

use kerm_chat_api::models::post::{Post, Reaction};
use kerm_chat_core::messages::{PostBuffer, next_selected_post_id};
use uuid::Uuid;

use super::{
    MessageRenderCache, PaginationState,
    post_nav::{compute_center_scroll_for_selection, compute_scroll_for_selection},
};

/// Distance from the top of the rendered stream (in lines) at which older posts are pre-fetched.
pub(crate) const PREFETCH_THRESHOLD_LINES: u16 = 15;

/// Self-contained scrollable, selectable message stream with its own render cache.
#[derive(Debug)]
pub(crate) struct MessageStreamState {
    pub(crate) buffer: PostBuffer,
    pub(crate) selected_post_id: Option<Uuid>,
    pub(crate) post_scroll_x: HashMap<Uuid, u16>,
    pub(crate) expanded_transcripts: HashSet<Uuid>,
    pub(crate) scroll_from_bottom: Cell<u16>,
    pub(crate) pending_scroll_to_selected: Cell<bool>,
    pub(crate) pending_ensure_selection_visible: Cell<bool>,
    pub(crate) pending_anchor: Cell<Option<(Uuid, u16)>>,
    pub(crate) last_max_scroll: Cell<u16>,
    pub(crate) render_cache: RefCell<MessageRenderCache>,
    pub(crate) posts_revision: u64,
}

impl Default for MessageStreamState {
    fn default() -> Self {
        Self {
            buffer: PostBuffer::new(),
            selected_post_id: None,
            post_scroll_x: HashMap::new(),
            expanded_transcripts: HashSet::new(),
            scroll_from_bottom: Cell::new(0),
            pending_scroll_to_selected: Cell::new(false),
            pending_ensure_selection_visible: Cell::new(false),
            pending_anchor: Cell::new(None),
            last_max_scroll: Cell::new(0),
            render_cache: RefCell::new(MessageRenderCache::default()),
            posts_revision: 1,
        }
    }
}

impl MessageStreamState {
    /// Creates a stream seeded with `posts`.
    #[must_use]
    pub(crate) fn with_posts(posts: Vec<Post>) -> Self {
        Self {
            buffer: PostBuffer::with_posts(posts),
            ..Self::default()
        }
    }

    /// Invalidates the render cache by incrementing `posts_revision`.
    pub(crate) const fn bump_revision(&mut self) {
        self.posts_revision = self.posts_revision.wrapping_add(1);
    }

    /// Clears posts, selection, and scroll offsets and invalidates the render cache.
    pub(crate) fn reset(&mut self) {
        let next_rev = self.posts_revision.wrapping_add(1);
        *self = Self {
            posts_revision: next_rev,
            ..Self::default()
        };
    }

    /// Scrolls up (older) by `lines`, clamped to `last_max_scroll`.
    pub(crate) fn scroll_up(&self, lines: u16) {
        self.scroll_by(lines, true);
    }

    /// Scrolls down (newer) by `lines`, clamping against `last_max_scroll` before subtracting.
    pub(crate) fn scroll_down(&self, lines: u16) {
        self.scroll_by(lines, false);
    }

    fn scroll_by(&self, lines: u16, up: bool) {
        let (max, cur) = (self.last_max_scroll.get(), self.scroll_from_bottom.get());
        self.scroll_from_bottom.set(if up {
            cur.saturating_add(lines).min(max)
        } else {
            cur.min(max).saturating_sub(lines)
        });
    }

    /// Jumps to the top (oldest loaded posts) and selects the oldest non-system post if present.
    pub(crate) fn scroll_to_top(&mut self) {
        let oldest = self
            .buffer
            .posts
            .iter()
            .find(|post| !post.is_system())
            .map(|post| post.id);
        self.jump_scroll(self.last_max_scroll.get(), oldest);
    }

    /// Jumps to the bottom (newest posts) and clears post selection.
    pub(crate) fn scroll_to_bottom(&mut self) {
        self.jump_scroll(0, None);
    }

    fn jump_scroll(&mut self, scroll: u16, selected: Option<Uuid>) {
        self.scroll_from_bottom.set(scroll);
        self.pending_scroll_to_selected.set(false);
        self.pending_ensure_selection_visible.set(false);
        self.pending_anchor.set(None);
        self.selected_post_id = selected;
    }

    /// Returns the page-scroll step for a stream viewport of `viewport_height` rows.
    #[must_use]
    pub(crate) const fn page_step(viewport_height: u16) -> u16 {
        match viewport_height {
            0 => 10,
            1..=3 => 1,
            h => h - 2,
        }
    }

    /// Returns the remaining rendered lines between the current viewport top and the stream top.
    #[must_use]
    pub(crate) const fn distance_from_top(&self) -> u16 {
        self.last_max_scroll
            .get()
            .saturating_sub(self.scroll_from_bottom.get())
    }

    /// Returns `true` when `pagination` has more pages and the viewport is within
    /// [`PREFETCH_THRESHOLD_LINES`] of the top.
    #[must_use]
    pub(crate) fn should_prefetch_older(&self, pagination: PaginationState) -> bool {
        pagination == PaginationState::HasMore
            && self.distance_from_top() <= PREFETCH_THRESHOLD_LINES
    }

    /// Returns `true` when `newer_pagination` has more pages and the viewport is within
    /// [`PREFETCH_THRESHOLD_LINES`] of the bottom.
    #[must_use]
    pub(crate) fn should_prefetch_newer(&self, newer_pagination: PaginationState) -> bool {
        newer_pagination == PaginationState::HasMore
            && self.scroll_from_bottom.get() <= PREFETCH_THRESHOLD_LINES
    }

    /// Moves selection by `delta` (`-1` older, `+1` newer) across non-system posts.
    pub(crate) fn move_selection(&mut self, delta: isize) {
        self.selected_post_id =
            next_selected_post_id(&self.buffer.posts, self.selected_post_id, delta);
    }

    /// Adjusts `scroll_from_bottom` just enough to keep the selected post visible in `viewport_height`.
    pub(crate) fn ensure_selection_visible(&self, viewport_height: u16) {
        if let Some(next_scroll) = compute_scroll_for_selection(
            self.selected_post_id,
            &self.render_cache.borrow(),
            viewport_height,
            self.scroll_from_bottom.get(),
        ) {
            self.scroll_from_bottom.set(next_scroll);
        }
    }

    /// Captures the current bottom-most post's distance from the stream end so appending newer
    /// posts keeps the viewport anchored at the user's current reading position.
    pub(crate) fn capture_bottom_anchor(&self) {
        let Some(anchor_id) = self
            .buffer
            .posts
            .iter()
            .rev()
            .find(|p| !p.is_system())
            .map(|p| p.id)
        else {
            return;
        };
        let cache = self.render_cache.borrow();
        let prev_below = cache
            .post_spans
            .iter()
            .find(|s| s.post_id == anchor_id)
            .map_or(1, |s| cache.total_lines.saturating_sub(s.end_line));
        self.pending_anchor.set(Some((anchor_id, prev_below)));
    }

    /// Adjusts `scroll_from_bottom` after newer posts are appended so the anchored post stays
    /// on the same viewport row.
    pub(crate) fn apply_pending_anchor(&self) {
        let Some((anchor_id, prev_below)) = self.pending_anchor.take() else {
            return;
        };
        let cache = self.render_cache.borrow();
        let Some(span) = cache.post_spans.iter().find(|s| s.post_id == anchor_id) else {
            return;
        };
        let added = cache
            .total_lines
            .saturating_sub(span.end_line)
            .saturating_sub(prev_below);
        if added > 0 {
            self.scroll_up(added);
        }
    }

    /// Consumes pending selection-scroll flags once spans are rendered.
    pub(crate) fn apply_pending_scroll_to_selected(&self, viewport_height: u16) {
        if self.pending_scroll_to_selected.take() {
            self.pending_ensure_selection_visible.set(false);
            if let Some(next_scroll) = compute_center_scroll_for_selection(
                self.selected_post_id,
                &self.render_cache.borrow(),
                viewport_height,
            ) {
                self.scroll_from_bottom.set(next_scroll);
            }
        } else if self.pending_ensure_selection_visible.take() {
            self.ensure_selection_visible(viewport_height);
        }
    }

    /// Returns the post rendered at terminal row `screen_y`, if any.
    #[must_use]
    pub(crate) fn post_id_at_screen_row(
        &self,
        screen_y: u16,
        stream_y: u16,
        top_line: u16,
    ) -> Option<Uuid> {
        let line = top_line.saturating_add(screen_y.saturating_sub(stream_y));
        self.render_cache
            .borrow()
            .post_spans
            .iter()
            .find(|span| line >= span.start_line && line < span.end_line)
            .map(|span| span.post_id)
    }

    /// Selects the post rendered at terminal row `screen_y`, returning `true` if one matched.
    pub(crate) fn select_at_screen_row(
        &mut self,
        screen_y: u16,
        stream_y: u16,
        top_line: u16,
    ) -> bool {
        self.post_id_at_screen_row(screen_y, stream_y, top_line)
            .inspect(|&id| self.selected_post_id = Some(id))
            .is_some()
    }

    /// Returns the currently selected non-system post, if any.
    #[must_use]
    pub(crate) fn selected_post(&self) -> Option<&Post> {
        let target_id = self.selected_post_id?;
        self.buffer
            .posts
            .iter()
            .find(|p| p.id == target_id && !p.is_system())
    }

    /// Returns the currently selected non-system, non-ephemeral post authored by `me_id`.
    #[must_use]
    pub(crate) fn selected_own_post(&self, me_id: Uuid) -> Option<&Post> {
        self.selected_post()
            .filter(|p| !p.is_ephemeral() && p.user_id == me_id)
    }

    /// Returns the latest non-system, non-integration post in this stream authored by `me_id`.
    #[must_use]
    pub(crate) fn latest_own_post(&self, me_id: Uuid) -> Option<&Post> {
        self.buffer.latest_own_post(me_id)
    }

    /// Returns all unique emoji shortcodes `me_id` reacted with on `post_id` if present.
    #[must_use]
    pub(crate) fn my_reaction_names(&self, post_id: Uuid, me_id: Uuid) -> Option<Vec<String>> {
        self.buffer.my_reaction_names(post_id, me_id)
    }

    /// Returns `true` when `post_id`'s voice transcript is currently expanded.
    #[must_use]
    pub(crate) fn is_transcript_expanded(&self, post_id: Uuid) -> bool {
        self.expanded_transcripts.contains(&post_id)
    }

    /// Toggles `post_id`'s voice transcript expansion state, bumps `posts_revision`,
    /// and returns the new expanded state.
    pub(crate) fn toggle_transcript_expanded(&mut self, post_id: Uuid) -> bool {
        let expanded = if self.expanded_transcripts.remove(&post_id) {
            false
        } else {
            self.expanded_transcripts.insert(post_id);
            true
        };
        self.bump_revision();
        expanded
    }

    /// Removes `post_id` if present and bumps `posts_revision`.
    pub(crate) fn remove_post(&mut self, post_id: Uuid) -> bool {
        if self.selected_post_id == Some(post_id) {
            self.selected_post_id = None;
        }
        self.post_scroll_x.remove(&post_id);
        self.expanded_transcripts.remove(&post_id);
        let removed = self.buffer.remove(post_id);
        if removed {
            self.bump_revision();
        }
        removed
    }

    /// Appends `reaction` to its matching post (deduplicated) and bumps `posts_revision`.
    pub(crate) fn apply_reaction_added(&mut self, reaction: &Reaction) -> bool {
        let added = self.buffer.apply_reaction_added(reaction);
        if added {
            self.bump_revision();
        }
        added
    }

    /// Removes a reaction matching `(post_id, user_id, emoji_name)` and bumps `posts_revision`.
    pub(crate) fn apply_reaction_removed(
        &mut self,
        post_id: Uuid,
        user_id: Uuid,
        emoji_name: &str,
    ) -> bool {
        let removed = self
            .buffer
            .apply_reaction_removed(post_id, user_id, emoji_name);
        if removed {
            self.bump_revision();
        }
        removed
    }
}
