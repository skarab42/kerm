//! Post stream buffer, upward pagination, read receipts, and typing state on [`AppState`].

use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

use kerm_chat_api::models::post::{Post, PostList};
use rust_i18n::t;
use tracing::info;
use uuid::Uuid;

use super::{
    AppState, LoadStatus, LoadedPostPage, MAX_CHANNEL_POSTS_BUFFER, POSTS_PAGE_SIZE,
    PaginationState, stream::is_deleted_post,
};

/// Duration before a received `client-user_typing` indicator expires automatically.
const TYPING_INDICATOR_TTL: Duration = Duration::from_secs(5);

/// Minimum interval between outgoing `client-user_typing` broadcasts.
const TYPING_SEND_THROTTLE: Duration = Duration::from_secs(4);

impl AppState {
    /// Resets all channel-scoped state (thread, edit mode, pending attachments, message stream,
    /// pagination cursors, typing indicators, and plan limitation flag).
    pub(crate) fn reset_active_channel_state(&mut self) {
        self.close_thread();
        if self.editing_post.take().is_some_and(|e| !e.in_thread) {
            self.clear_composer();
        }
        self.pending_attachments.clear();
        self.stream.reset();
        self.oldest_post_id = None;
        self.pagination = PaginationState::Exhausted;
        self.next_older_posts_request_id();
        self.typing_users.clear();
        self.has_limitation = false;
    }

    /// Replaces or merges the active channel's posts with a newly fetched [`PostList`] if not stale.
    pub(crate) fn apply_post_list(&mut self, page: LoadedPostPage) {
        if self.active_channel_id != Some(page.channel_id)
            || page.request_id != self.posts_request_id
        {
            return;
        }
        self.insert_users(page.users);

        let fetched: Vec<Post> = page
            .posts
            .order
            .iter()
            .rev()
            .filter_map(|id| page.posts.posts.get(id).cloned())
            .filter(|post| !post.is_thread_reply() && !is_deleted_post(post))
            .collect();

        if page.reset_scroll || self.stream.posts.is_empty() {
            let mut ordered = fetched;
            if self.load_status == LoadStatus::LoadingMessages && !self.stream.posts.is_empty() {
                let fetched_ids: HashSet<Uuid> = ordered.iter().map(|p| p.id).collect();
                for local in self.stream.posts.drain(..) {
                    if !fetched_ids.contains(&local.id) && !is_deleted_post(&local) {
                        ordered.push(local);
                    }
                }
            }
            ordered.sort_by_key(|post| post.create_at);
            self.stream.posts = ordered;
            self.oldest_post_id = page.posts.order.last().copied();
            self.pagination = next_pagination_state(&page.posts, self.stream.posts.len());
            self.stream.scroll_from_bottom = 0;
        } else {
            let covers_entire_channel = page.posts.prev_post_id.is_none()
                && page.posts.order.len() < usize::from(POSTS_PAGE_SIZE);
            merge_posts_into_buffer(&mut self.stream.posts, fetched, covers_entire_channel);
            if self.oldest_post_id.is_none() {
                self.oldest_post_id = page.posts.order.last().copied();
                self.pagination = next_pagination_state(&page.posts, self.stream.posts.len());
            }
        }

        self.stream.bump_revision();
        self.has_limitation |= page.posts.has_limitation;
        self.load_status = LoadStatus::Ready;
    }

    /// Prepends an older paginated [`PostList`] into the active channel buffer without shifting scroll.
    pub(crate) fn prepend_older_posts(&mut self, page: LoadedPostPage) {
        if self.active_channel_id != Some(page.channel_id)
            || page.request_id != self.older_posts_request_id
        {
            return;
        }
        self.insert_users(page.users);

        self.has_limitation |= page.posts.has_limitation;

        let prev_oldest = self.oldest_post_id;
        let new_oldest = page.posts.order.last().copied();
        if page.posts.order.is_empty() || new_oldest == prev_oldest {
            self.pagination = PaginationState::Exhausted;
            self.stream.bump_revision();
            return;
        }

        let existing_ids: HashSet<Uuid> = self.stream.posts.iter().map(|p| p.id).collect();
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

        let new_post_count = older.len();
        if !older.is_empty() {
            self.stream.posts.extend(older);
            self.stream.posts.sort_by_key(|post| post.create_at);
            if self.stream.posts.len() > MAX_CHANNEL_POSTS_BUFFER {
                let excess = self.stream.posts.len() - MAX_CHANNEL_POSTS_BUFFER;
                self.stream.posts.drain(..excess);
            }
        }

        self.oldest_post_id = new_oldest;
        self.pagination = next_pagination_state(&page.posts, self.stream.posts.len());
        self.stream.bump_revision();
        info!(
            fetched = page.posts.order.len(),
            new_posts = new_post_count,
            buffered = self.stream.posts.len(),
            pagination = ?self.pagination,
            "older posts page merged"
        );
    }

    /// Inserts or updates a single post in the active channel and/or open thread stream.
    pub(crate) fn upsert_post(&mut self, post: Post) {
        if self.active_channel_id != Some(post.channel_id) {
            return;
        }
        if is_deleted_post(&post) {
            self.remove_post_by_id(post.id);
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
        if let Some(existing) = self.stream.posts.iter_mut().find(|p| p.id == post.id) {
            *existing = post;
        } else {
            self.stream.posts.push(post);
            self.stream.posts.sort_by_key(|p| p.create_at);
        }
        self.stream.bump_revision();
    }

    /// Returns `Some((channel_id, latest_post_id))` if a deduplicated `view_channel` read receipt
    /// should be sent (active channel scrolled to bottom and latest post not yet acknowledged).
    pub(crate) fn take_pending_read_receipt(&mut self) -> Option<(Uuid, Uuid)> {
        if self.stream.scroll_from_bottom != 0 {
            return None;
        }
        let channel_id = self.active_channel_id?;
        let latest_id = self.stream.posts.last()?.id;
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
