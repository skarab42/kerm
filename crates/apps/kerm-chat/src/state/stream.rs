//! Reusable message-stream state and selection/reaction/hit-test helpers shared by channel & thread streams.

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
};

use kerm_chat_api::models::post::{Post, PostMetadata, Reaction};
use uuid::Uuid;

use super::{
    MessageRenderCache, PaginationState,
    post_nav::{
        compute_center_scroll_for_selection, compute_scroll_for_selection, next_selected_post_id,
    },
};

/// Distance from the top of the rendered stream (in lines) at which older posts are pre-fetched.
pub(crate) const PREFETCH_THRESHOLD_LINES: u16 = 15;

/// Self-contained scrollable, selectable message stream with its own render cache.
#[derive(Debug)]
pub(crate) struct MessageStreamState {
    pub(crate) posts: Vec<Post>,
    pub(crate) selected_post_id: Option<Uuid>,
    pub(crate) scroll_from_bottom: Cell<u16>,
    pub(crate) pending_scroll_to_selected: Cell<bool>,
    pub(crate) pending_anchor: Cell<Option<(Uuid, u16)>>,
    pub(crate) last_max_scroll: Cell<u16>,
    pub(crate) render_cache: RefCell<MessageRenderCache>,
    pub(crate) posts_revision: u64,
}

impl Default for MessageStreamState {
    fn default() -> Self {
        Self {
            posts: Vec::new(),
            selected_post_id: None,
            scroll_from_bottom: Cell::new(0),
            pending_scroll_to_selected: Cell::new(false),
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
            posts,
            ..Self::default()
        }
    }

    /// Invalidates the render cache by incrementing `posts_revision`.
    pub(crate) const fn bump_revision(&mut self) {
        self.posts_revision = self.posts_revision.wrapping_add(1);
    }

    /// Clears posts, selection, and scroll offsets and invalidates the render cache.
    pub(crate) fn reset(&mut self) {
        self.posts.clear();
        self.selected_post_id = None;
        self.scroll_from_bottom.set(0);
        self.pending_scroll_to_selected.set(false);
        self.pending_anchor.set(None);
        self.last_max_scroll.set(0);
        self.bump_revision();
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
        let max_scroll = self.last_max_scroll.get();
        let current = self.scroll_from_bottom.get();
        let next = if up {
            current.saturating_add(lines).min(max_scroll)
        } else {
            current.min(max_scroll).saturating_sub(lines)
        };
        self.scroll_from_bottom.set(next);
    }

    /// Jumps to the bottom (newest posts) and clears post selection.
    pub(crate) fn scroll_to_bottom(&mut self) {
        self.scroll_from_bottom.set(0);
        self.pending_scroll_to_selected.set(false);
        self.pending_anchor.set(None);
        self.selected_post_id = None;
    }

    /// Returns the page-scroll step for a stream viewport of `viewport_height` rows.
    #[must_use]
    pub(crate) const fn page_step(viewport_height: u16) -> u16 {
        if viewport_height == 0 {
            10
        } else {
            let reduced = viewport_height.saturating_sub(2);
            if reduced == 0 { 1 } else { reduced }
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

    /// Merges newer paginated posts chronologically, deduplicating by ID and trimming oldest
    /// posts from the top when exceeding `max_buffer`. Returns the number of inserted posts.
    pub(crate) fn merge_newer_posts(&mut self, incoming: Vec<Post>, max_buffer: usize) -> usize {
        let existing_ids: HashSet<Uuid> = self.posts.iter().map(|p| p.id).collect();
        let added: Vec<Post> = incoming
            .into_iter()
            .filter(|p| !existing_ids.contains(&p.id))
            .collect();
        let count = added.len();
        if count > 0 {
            self.posts.extend(added);
            self.posts.sort_by_key(|p| p.create_at);
            if self.posts.len() > max_buffer {
                let excess = self.posts.len() - max_buffer;
                self.posts.drain(..excess);
            }
        }
        count
    }

    /// Moves selection by `delta` (`-1` older, `+1` newer) across non-system posts.
    pub(crate) fn move_selection(&mut self, delta: isize) {
        self.selected_post_id = next_selected_post_id(&self.posts, self.selected_post_id, delta);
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

    /// Consumes `pending_scroll_to_selected` once spans are rendered and centers the target post.
    pub(crate) fn apply_pending_scroll_to_selected(&self, viewport_height: u16) {
        if !self.pending_scroll_to_selected.take() {
            return;
        }
        if let Some(next_scroll) = compute_center_scroll_for_selection(
            self.selected_post_id,
            &self.render_cache.borrow(),
            viewport_height,
        ) {
            self.scroll_from_bottom.set(next_scroll);
        }
    }

    /// Selects the post rendered at terminal row `screen_y`, returning `true` if one matched.
    pub(crate) fn select_at_screen_row(
        &mut self,
        screen_y: u16,
        stream_y: u16,
        top_line: u16,
    ) -> bool {
        let line = top_line.saturating_add(screen_y.saturating_sub(stream_y));
        let hit = self
            .render_cache
            .borrow()
            .post_spans
            .iter()
            .find(|span| line >= span.start_line && line < span.end_line)
            .map(|span| span.post_id);
        if let Some(post_id) = hit {
            self.selected_post_id = Some(post_id);
            true
        } else {
            false
        }
    }

    /// Returns the currently selected non-system post, if any.
    #[must_use]
    pub(crate) fn selected_post(&self) -> Option<&Post> {
        let target_id = self.selected_post_id?;
        self.posts
            .iter()
            .find(|p| p.id == target_id && !p.is_system())
    }

    /// Returns the currently selected non-system post authored by `me_id`.
    #[must_use]
    pub(crate) fn selected_own_post(&self, me_id: Uuid) -> Option<&Post> {
        self.selected_post().filter(|p| p.user_id == me_id)
    }

    /// Returns the latest non-system, non-integration post in this stream authored by `me_id`.
    #[must_use]
    pub(crate) fn latest_own_post(&self, me_id: Uuid) -> Option<&Post> {
        self.posts
            .iter()
            .rev()
            .find(|p| !p.is_system() && !p.is_from_integration() && p.user_id == me_id)
    }

    /// Returns all unique emoji shortcodes `me_id` reacted with on `post_id` if found here.
    #[must_use]
    pub(crate) fn my_reaction_names(&self, post_id: Uuid, me_id: Uuid) -> Option<Vec<String>> {
        let post = self.posts.iter().find(|p| p.id == post_id)?;
        let mut names = Vec::new();
        if let Some(meta) = &post.metadata {
            for react in &meta.reactions {
                if react.user_id == me_id && !names.contains(&react.emoji_name) {
                    names.push(react.emoji_name.clone());
                }
            }
        }
        Some(names)
    }

    /// Removes `post_id` if present and bumps `posts_revision`.
    pub(crate) fn remove_post(&mut self, post_id: Uuid) -> bool {
        let before = self.posts.len();
        self.posts.retain(|p| p.id != post_id);
        if self.selected_post_id == Some(post_id) {
            self.selected_post_id = None;
        }
        let removed = self.posts.len() != before;
        if removed {
            self.bump_revision();
        }
        removed
    }

    /// Appends `reaction` to its matching post (deduplicated) and bumps `posts_revision`.
    pub(crate) fn apply_reaction_added(&mut self, reaction: &Reaction) -> bool {
        let Some(post) = self.posts.iter_mut().find(|p| p.id == reaction.post_id) else {
            return false;
        };
        let meta = post.metadata.get_or_insert_with(PostMetadata::default);
        let exists = meta
            .reactions
            .iter()
            .any(|r| r.user_id == reaction.user_id && r.emoji_name == reaction.emoji_name);
        if exists {
            return false;
        }
        meta.reactions.push(reaction.clone());
        self.bump_revision();
        true
    }

    /// Removes a reaction matching `(post_id, user_id, emoji_name)` and bumps `posts_revision`.
    pub(crate) fn apply_reaction_removed(
        &mut self,
        post_id: Uuid,
        user_id: Uuid,
        emoji_name: &str,
    ) -> bool {
        let Some(post) = self.posts.iter_mut().find(|p| p.id == post_id) else {
            return false;
        };
        let Some(meta) = post.metadata.as_mut() else {
            return false;
        };
        let before = meta.reactions.len();
        meta.reactions
            .retain(|r| !(r.user_id == user_id && r.emoji_name == emoji_name));
        let removed = meta.reactions.len() != before;
        if removed {
            self.bump_revision();
        }
        removed
    }
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::post::Post;
    use serde_json::json;
    use uuid::Uuid;

    use super::MessageStreamState;

    #[test]
    fn latest_own_post_skips_webhook_posts_carrying_creator_user_id()
    -> Result<(), serde_json::Error> {
        let me_id = Uuid::from_u128(99);
        let ch_id = Uuid::from_u128(1);
        let human: Post = serde_json::from_value(json!({
            "id": Uuid::from_u128(10),
            "channel_id": ch_id,
            "user_id": me_id,
            "message": "my own message",
            "create_at": 1_765_026_000_000_u64,
        }))?;
        let webhook: Post = serde_json::from_value(json!({
            "id": Uuid::from_u128(11),
            "channel_id": ch_id,
            "user_id": me_id,
            "message": "automated alert",
            "create_at": 1_765_026_010_000_u64,
            "props": {
                "from_webhook": "true",
                "override_username": "Grafana Alerting",
            }
        }))?;
        let bot_post: Post = serde_json::from_value(json!({
            "id": Uuid::from_u128(12),
            "channel_id": ch_id,
            "user_id": me_id,
            "message": "bot notice",
            "create_at": 1_765_026_020_000_u64,
            "props": {
                "from_bot": "true",
                "override_username": "Release Bot",
            }
        }))?;

        let mut stream =
            MessageStreamState::with_posts(vec![human.clone(), webhook.clone(), bot_post]);
        assert_eq!(stream.latest_own_post(me_id).map(|p| p.id), Some(human.id));

        // Explicit selection in Messages pane still allows managing a selected webhook post.
        stream.selected_post_id = Some(webhook.id);
        assert_eq!(
            stream.selected_own_post(me_id).map(|p| p.id),
            Some(webhook.id)
        );
        Ok(())
    }

    #[test]
    fn capture_bottom_anchor_skips_trailing_system_post() -> Result<(), serde_json::Error> {
        let ch_id = Uuid::from_u128(1);
        let user_post: Post = serde_json::from_value(json!({
            "id": Uuid::from_u128(20),
            "channel_id": ch_id,
            "user_id": Uuid::from_u128(99),
            "message": "regular message",
            "create_at": 1_765_026_000_000_u64,
        }))?;
        let system_post: Post = serde_json::from_value(json!({
            "id": Uuid::from_u128(21),
            "channel_id": ch_id,
            "user_id": Uuid::from_u128(99),
            "type": "system_join_channel",
            "message": "alice joined the channel",
            "create_at": 1_765_026_010_000_u64,
        }))?;
        let stream = MessageStreamState::with_posts(vec![user_post.clone(), system_post]);
        stream.capture_bottom_anchor();
        assert_eq!(stream.pending_anchor.get(), Some((user_post.id, 1)));
        Ok(())
    }
}
