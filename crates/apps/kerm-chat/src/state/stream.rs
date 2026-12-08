//! Reusable message-stream state and selection/reaction/hit-test helpers shared by channel & thread streams.

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
};

use kerm_chat_api::models::post::{Post, PostMetadata, Reaction};
use uuid::Uuid;

use super::MessageRenderCache;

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
        if let Some(post_id) =
            hit_test_post(&self.render_cache.borrow(), screen_y, stream_y, top_line)
        {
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

    /// Removes `post_id` if present and bumps `posts_revision`.
    pub(crate) fn remove_post(&mut self, post_id: Uuid) -> bool {
        let before = self.posts.len();
        self.posts.retain(|p| p.id != post_id);
        if self.selected_post_id == Some(post_id) {
            self.selected_post_id = None;
        }
        if self.posts.len() == before {
            false
        } else {
            self.posts_revision = self.posts_revision.wrapping_add(1);
            true
        }
    }

    /// Appends `reaction` to its matching post (deduplicated) and bumps `posts_revision`.
    pub(crate) fn apply_reaction_added(&mut self, reaction: &Reaction) -> bool {
        if add_reaction_in_posts(&mut self.posts, reaction) {
            self.posts_revision = self.posts_revision.wrapping_add(1);
            true
        } else {
            false
        }
    }

    /// Removes a reaction matching `(post_id, user_id, emoji_name)` and bumps `posts_revision`.
    pub(crate) fn apply_reaction_removed(
        &mut self,
        post_id: Uuid,
        user_id: Uuid,
        emoji_name: &str,
    ) -> bool {
        if remove_reaction_in_posts(&mut self.posts, post_id, user_id, emoji_name) {
            self.posts_revision = self.posts_revision.wrapping_add(1);
            true
        } else {
            false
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

/// Computes the adjusted `scroll_from_bottom` needed to keep `selected_post_id` inside `view_h`.
pub(super) fn compute_scroll_for_selection(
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

/// Hit-tests `screen_y` against `cache.post_spans` for a stream starting at `stream_y`.
pub(super) fn hit_test_post(
    cache: &MessageRenderCache,
    screen_y: u16,
    stream_y: u16,
    top_line: u16,
) -> Option<Uuid> {
    let line = top_line.saturating_add(screen_y.saturating_sub(stream_y));
    cache
        .post_spans
        .iter()
        .find(|span| line >= span.start_line && line < span.end_line)
        .map(|span| span.post_id)
}

/// Appends `reaction` to the matching post in `posts` if not already present.
pub(super) fn add_reaction_in_posts(posts: &mut [Post], reaction: &Reaction) -> bool {
    let Some(post) = posts.iter_mut().find(|p| p.id == reaction.post_id) else {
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
    true
}

/// Removes a reaction matching `(post_id, user_id, emoji_name)` from `posts`.
pub(super) fn remove_reaction_in_posts(
    posts: &mut [Post],
    post_id: Uuid,
    user_id: Uuid,
    emoji_name: &str,
) -> bool {
    let Some(post) = posts.iter_mut().find(|p| p.id == post_id) else {
        return false;
    };
    let Some(meta) = post.metadata.as_mut() else {
        return false;
    };
    let before = meta.reactions.len();
    meta.reactions
        .retain(|r| !(r.user_id == user_id && r.emoji_name == emoji_name));
    meta.reactions.len() != before
}

/// Returns all unique emoji shortcodes `me_id` reacted with on `post_id` if found in `posts`.
pub(super) fn my_reactions_in_posts(
    posts: &[Post],
    post_id: Uuid,
    me_id: Uuid,
) -> Option<Vec<String>> {
    let post = posts.iter().find(|p| p.id == post_id)?;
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

/// Prepends older thread posts without duplicates and sorts root-first chronologically.
pub(super) fn merge_older_thread_posts(
    posts: &mut Vec<Post>,
    incoming: Vec<Post>,
    root_post_id: Uuid,
) {
    for post in incoming {
        if !posts.iter().any(|p| p.id == post.id) {
            posts.push(post);
        }
    }
    posts.sort_by_key(|post| (post.id != root_post_id, post.create_at));
}

/// Merges a refreshed newest thread page while preserving older paginated replies.
pub(super) fn merge_thread_refresh(
    posts: &mut Vec<Post>,
    incoming: Vec<Post>,
    root_post_id: Uuid,
    has_next: bool,
) {
    if incoming.is_empty() {
        return;
    }
    let incoming_ids: HashSet<Uuid> = incoming.iter().map(|p| p.id).collect();
    let window_start = if has_next {
        incoming
            .iter()
            .filter(|p| p.id != root_post_id)
            .map(|p| p.create_at)
            .min()
            .unwrap_or(u64::MAX)
    } else {
        0
    };
    posts.retain(|post| {
        post.id == root_post_id || post.create_at < window_start || incoming_ids.contains(&post.id)
    });
    for post in incoming {
        if let Some(existing) = posts.iter_mut().find(|p| p.id == post.id) {
            *existing = post;
        } else {
            posts.push(post);
        }
    }
    posts.sort_by_key(|post| (post.id != root_post_id, post.create_at));
}
