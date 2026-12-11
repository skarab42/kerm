//! Reusable message-stream state and selection/reaction/hit-test helpers shared by channel & thread streams.

use std::cell::{Cell, RefCell};

use kerm_chat_api::models::post::{Post, PostMetadata, Reaction};
use uuid::Uuid;

use super::{MessageRenderCache, PaginationState};

/// Distance from the top of the rendered stream (in lines) at which older posts are pre-fetched.
pub(crate) const PREFETCH_THRESHOLD_LINES: u16 = 15;

/// Self-contained scrollable, selectable message stream with its own render cache.
#[derive(Debug)]
pub(crate) struct MessageStreamState {
    pub(crate) posts: Vec<Post>,
    pub(crate) selected_post_id: Option<Uuid>,
    pub(crate) scroll_from_bottom: u16,
    pub(crate) last_max_scroll: Cell<u16>,
    pub(crate) render_cache: RefCell<MessageRenderCache>,
    pub(crate) posts_revision: u64,
}

impl Default for MessageStreamState {
    fn default() -> Self {
        Self {
            posts: Vec::new(),
            selected_post_id: None,
            scroll_from_bottom: 0,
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
        self.scroll_from_bottom = 0;
        self.last_max_scroll.set(0);
        self.bump_revision();
    }

    /// Scrolls up (older) by `lines`, clamped to `last_max_scroll`.
    pub(crate) fn scroll_up(&mut self, lines: u16) {
        let max_scroll = self.last_max_scroll.get();
        self.scroll_from_bottom = self
            .scroll_from_bottom
            .saturating_add(lines)
            .min(max_scroll);
    }

    /// Scrolls down (newer) by `lines`, clamping against `last_max_scroll` before subtracting.
    pub(crate) fn scroll_down(&mut self, lines: u16) {
        let max_scroll = self.last_max_scroll.get();
        self.scroll_from_bottom = self
            .scroll_from_bottom
            .min(max_scroll)
            .saturating_sub(lines);
    }

    /// Jumps to the bottom (newest posts) and clears post selection.
    pub(crate) const fn scroll_to_bottom(&mut self) {
        self.scroll_from_bottom = 0;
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
            .saturating_sub(self.scroll_from_bottom)
    }

    /// Returns `true` when `pagination` has more pages and the viewport is within
    /// [`PREFETCH_THRESHOLD_LINES`] of the top.
    #[must_use]
    pub(crate) fn should_prefetch_older(&self, pagination: PaginationState) -> bool {
        pagination == PaginationState::HasMore
            && self.distance_from_top() <= PREFETCH_THRESHOLD_LINES
    }

    /// Moves selection by `delta` (`-1` older, `+1` newer) across non-system posts.
    pub(crate) fn move_selection(&mut self, delta: isize) {
        self.selected_post_id = next_selected_post_id(&self.posts, self.selected_post_id, delta);
    }

    /// Adjusts `scroll_from_bottom` just enough to keep the selected post visible in `viewport_height`.
    pub(crate) fn ensure_selection_visible(&mut self, viewport_height: u16) {
        if let Some(next_scroll) = compute_scroll_for_selection(
            self.selected_post_id,
            &self.render_cache.borrow(),
            viewport_height,
            self.scroll_from_bottom,
        ) {
            self.scroll_from_bottom = next_scroll;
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

/// Returns `true` if `post` has been soft-deleted (`delete_at > 0`).
pub(super) fn is_deleted_post(post: &Post) -> bool {
    post.delete_at.is_some_and(|ts| ts > 0)
}

/// Computes the next selected non-system post ID when moving by `delta`.
fn next_selected_post_id(posts: &[Post], current: Option<Uuid>, delta: isize) -> Option<Uuid> {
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

/// Computes the adjusted `scroll_from_bottom` needed to keep `selected_post_id` inside `view_h`.
fn compute_scroll_for_selection(
    selected_post_id: Option<Uuid>,
    cache: &MessageRenderCache,
    view_h: u16,
    current_scroll: u16,
) -> Option<u16> {
    let target_id = selected_post_id?;
    if view_h == 0 {
        return None;
    }
    let span = cache.post_spans.iter().find(|s| s.post_id == target_id)?;
    let max_scroll = cache.total_lines.saturating_sub(view_h);
    let top = max_scroll.saturating_sub(current_scroll.min(max_scroll));
    let bottom = top.saturating_add(view_h);

    let new_top = if span.start_line < top {
        span.start_line
    } else if span.end_line > bottom {
        span.end_line.saturating_sub(view_h)
    } else {
        return None;
    };
    Some(max_scroll.saturating_sub(new_top.min(max_scroll)))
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
}
