//! Post stream buffer, upward pagination, read receipts, and typing state on [`AppState`].

use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

use kerm_chat_api::models::post::{Post, PostList, Reaction};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    AppState, LoadStatus, LoadedPostPage, MAX_CHANNEL_POSTS_BUFFER, POSTS_PAGE_SIZE,
    PaginationState,
    stream::{
        add_reaction_in_posts, compute_scroll_for_selection, hit_test_post, my_reactions_in_posts,
        next_selected_post_id, remove_reaction_in_posts,
    },
};

/// Duration before a received `client-user_typing` indicator expires automatically.
const TYPING_INDICATOR_TTL: Duration = Duration::from_secs(5);

/// Minimum interval between outgoing `client-user_typing` broadcasts.
const TYPING_SEND_THROTTLE: Duration = Duration::from_secs(4);

impl AppState {
    /// Clears locally displayed posts in the active channel without affecting the server.
    pub(crate) fn clear_local_posts(&mut self) {
        self.posts.clear();
        self.selected_post_id = None;
        self.editing_post = None;
        self.oldest_post_id = None;
        self.pagination = PaginationState::Exhausted;
        self.older_posts_request_id = self.older_posts_request_id.wrapping_add(1);
        self.scroll_from_bottom = 0;
        self.last_max_scroll.set(0);
        self.posts_revision = self.posts_revision.wrapping_add(1);
    }

    /// Replaces or merges the active channel's posts with a newly fetched [`PostList`] if not stale.
    pub(crate) fn apply_post_list(&mut self, page: LoadedPostPage) {
        self.insert_users(page.users);
        if self.active_channel_id != Some(page.channel_id)
            || page.request_id != self.posts_request_id
        {
            return;
        }

        let fetched: Vec<Post> = page
            .posts
            .order
            .iter()
            .rev()
            .filter_map(|id| page.posts.posts.get(id).cloned())
            .filter(|post| !post.is_thread_reply() && !is_deleted_post(post))
            .collect();

        if page.reset_scroll || self.posts.is_empty() {
            let mut ordered = fetched;
            if self.load_status == LoadStatus::LoadingMessages && !self.posts.is_empty() {
                let fetched_ids: HashSet<Uuid> = ordered.iter().map(|p| p.id).collect();
                for local in self.posts.drain(..) {
                    if !fetched_ids.contains(&local.id) && !is_deleted_post(&local) {
                        ordered.push(local);
                    }
                }
            }
            ordered.sort_by_key(|post| post.create_at);
            self.posts = ordered;
            self.oldest_post_id = page.posts.order.last().copied();
            self.pagination = next_pagination_state(&page.posts, self.posts.len());
            self.scroll_from_bottom = 0;
        } else {
            let covers_entire_channel = page.posts.prev_post_id.is_none()
                && page.posts.order.len() < usize::from(POSTS_PAGE_SIZE);
            merge_posts_into_buffer(&mut self.posts, fetched, covers_entire_channel);
            if self.oldest_post_id.is_none() {
                self.oldest_post_id = page.posts.order.last().copied();
                self.pagination = next_pagination_state(&page.posts, self.posts.len());
            }
        }

        self.posts_revision = self.posts_revision.wrapping_add(1);
        self.has_limitation |= page.posts.has_limitation;
        self.load_status = LoadStatus::Ready;
    }

    /// Prepends an older paginated [`PostList`] into the active channel buffer without shifting scroll.
    pub(crate) fn prepend_older_posts(&mut self, page: LoadedPostPage) {
        self.insert_users(page.users);
        if self.active_channel_id != Some(page.channel_id)
            || page.request_id != self.older_posts_request_id
        {
            return;
        }

        self.has_limitation |= page.posts.has_limitation;

        let prev_oldest = self.oldest_post_id;
        let new_oldest = page.posts.order.last().copied();
        if page.posts.order.is_empty() || new_oldest == prev_oldest {
            self.pagination = PaginationState::Exhausted;
            self.posts_revision = self.posts_revision.wrapping_add(1);
            return;
        }

        let existing_ids: HashSet<Uuid> = self.posts.iter().map(|p| p.id).collect();
        let older: Vec<Post> = page
            .posts
            .order
            .iter()
            .rev()
            .filter_map(|id| page.posts.posts.get(id).cloned())
            .filter(|post| {
                !post.is_thread_reply()
                    && !is_deleted_post(post)
                    && !existing_ids.contains(&post.id)
            })
            .collect();

        if !older.is_empty() {
            self.posts.extend(older);
            self.posts.sort_by_key(|post| post.create_at);
            if self.posts.len() > MAX_CHANNEL_POSTS_BUFFER {
                let excess = self.posts.len() - MAX_CHANNEL_POSTS_BUFFER;
                self.posts.drain(..excess);
            }
        }

        self.oldest_post_id = new_oldest;
        self.pagination = next_pagination_state(&page.posts, self.posts.len());
        self.posts_revision = self.posts_revision.wrapping_add(1);
    }

    /// Inserts or updates a single post in the active channel and/or open thread stream.
    pub(crate) fn upsert_post(&mut self, post: Post) {
        if self.active_channel_id != Some(post.channel_id) {
            return;
        }
        if post.is_thread_reply() {
            self.upsert_thread_reply(post);
            return;
        }
        if self
            .thread
            .as_deref()
            .is_some_and(|t| t.root_post_id == post.id)
        {
            self.upsert_thread_reply(post.clone());
        }
        if is_deleted_post(&post) {
            self.posts.retain(|p| p.id != post.id);
            if self.selected_post_id == Some(post.id) {
                self.selected_post_id = None;
            }
        } else if let Some(existing) = self.posts.iter_mut().find(|p| p.id == post.id) {
            *existing = post;
        } else {
            self.posts.push(post);
            self.posts.sort_by_key(|p| p.create_at);
        }
        self.posts_revision = self.posts_revision.wrapping_add(1);
    }

    /// Returns `Some((channel_id, latest_post_id))` if a deduplicated `view_channel` read receipt
    /// should be sent (active channel scrolled to bottom and latest post not yet acknowledged).
    pub(crate) fn take_pending_read_receipt(&mut self) -> Option<(Uuid, Uuid)> {
        if self.scroll_from_bottom != 0 {
            return None;
        }
        let channel_id = self.active_channel_id?;
        let latest_id = self.posts.last()?.id;
        if self.last_viewed_post.get(&channel_id) == Some(&latest_id) {
            return None;
        }
        self.last_viewed_post.insert(channel_id, latest_id);
        Some((channel_id, latest_id))
    }

    /// Rolls back an optimistic read-receipt entry when `view_channel` fails.
    pub(crate) fn rollback_read_receipt(&mut self, channel_id: Uuid, post_id: Uuid) {
        if self.last_viewed_post.get(&channel_id) == Some(&post_id) {
            self.last_viewed_post.remove(&channel_id);
        }
    }

    /// Records that `user_id` is currently typing in the active channel.
    pub(crate) fn record_typing(&mut self, channel_id: Uuid, user_id: Uuid) {
        if self.active_channel_id != Some(channel_id) {
            return;
        }
        if self.me.as_ref().is_some_and(|me| me.id == user_id) {
            return;
        }
        self.typing_users.insert(user_id, Instant::now());
    }

    /// Removes expired typing indicators older than [`TYPING_INDICATOR_TTL`].
    pub(crate) fn prune_expired_typing(&mut self) {
        let now = Instant::now();
        self.typing_users
            .retain(|_, seen_at| now.saturating_duration_since(*seen_at) < TYPING_INDICATOR_TTL);
    }

    /// Returns `true` if enough time has passed to broadcast another `client-user_typing` event.
    pub(crate) fn should_emit_local_typing(&mut self) -> bool {
        let now = Instant::now();
        let ready = self
            .last_typing_sent
            .is_none_or(|prev| now.saturating_duration_since(prev) >= TYPING_SEND_THROTTLE);
        if ready {
            self.last_typing_sent = Some(now);
        }
        ready
    }

    /// Returns a formatted localized typing status string if anyone is typing in the active channel.
    #[must_use]
    pub(crate) fn typing_banner(&self) -> Option<String> {
        let now = Instant::now();
        let mut names: Vec<String> = self
            .typing_users
            .iter()
            .filter(|(_, seen_at)| now.saturating_duration_since(**seen_at) < TYPING_INDICATOR_TTL)
            .map(|(uid, _)| {
                self.users.get(uid).map_or_else(
                    || t!("messages.unknown_author").into_owned(),
                    |user| user.display_label().to_owned(),
                )
            })
            .collect();
        names.sort();
        names.dedup();

        match names.as_slice() {
            [] => None,
            [one] => Some(t!("typing.single", name = one.as_str()).into_owned()),
            [first, second] => Some(
                t!(
                    "typing.pair",
                    first = first.as_str(),
                    second = second.as_str()
                )
                .into_owned(),
            ),
            many => Some(t!("typing.many", count = many.len()).into_owned()),
        }
    }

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
                self.sync_root_reply_count(root_id, count);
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

fn next_pagination_state(page: &PostList, buffered_len: usize) -> PaginationState {
    if page.order.is_empty() || buffered_len >= MAX_CHANNEL_POSTS_BUFFER {
        return PaginationState::Exhausted;
    }
    if page.prev_post_id.is_some() || page.order.len() >= usize::from(POSTS_PAGE_SIZE) {
        PaginationState::HasMore
    } else {
        PaginationState::Exhausted
    }
}

fn is_deleted_post(post: &Post) -> bool {
    post.delete_at.is_some_and(|ts| ts > 0)
}

fn merge_posts_into_buffer(
    buffer: &mut Vec<Post>,
    incoming: Vec<Post>,
    covers_entire_channel: bool,
) {
    if incoming.is_empty() {
        if covers_entire_channel {
            buffer.clear();
        }
        return;
    }

    let incoming_ids: HashSet<Uuid> = incoming.iter().map(|p| p.id).collect();
    let window_start = if covers_entire_channel {
        0
    } else {
        incoming.iter().map(|p| p.create_at).min().unwrap_or(0)
    };
    buffer.retain(|post| post.create_at < window_start || incoming_ids.contains(&post.id));

    for post in incoming {
        if let Some(existing) = buffer.iter_mut().find(|p| p.id == post.id) {
            *existing = post;
        } else {
            buffer.push(post);
        }
    }
    buffer.sort_by_key(|post| post.create_at);
    if buffer.len() > MAX_CHANNEL_POSTS_BUFFER {
        let excess = buffer.len() - MAX_CHANNEL_POSTS_BUFFER;
        buffer.drain(..excess);
    }
}
