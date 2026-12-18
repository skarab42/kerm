//! Post stream buffer, bidirectional pagination, and read receipts on [`AppState`].

use std::collections::HashSet;

use kerm_chat_api::models::{
    channel::compute_channel_unread,
    post::{Post, PostList},
};
use tracing::info;
use uuid::Uuid;

use super::{
    AppState, LoadStatus, LoadedPostPage, MAX_CHANNEL_POSTS_BUFFER, POSTS_PAGE_SIZE,
    PaginationState,
};

impl AppState {
    /// Resets all channel-scoped state (thread, edit mode, pending attachments, message stream,
    /// pagination cursors, typing indicators, and plan limitation flag).
    pub(crate) fn reset_active_channel_state(&mut self) {
        self.close_thread();
        if self.editing_post.take().is_some_and(|e| !e.in_thread) {
            self.clear_composer();
        }
        self.pending_attachments.clear();
        self.protected_channel_draft = None;
        self.stream.reset();
        self.oldest_post_id = None;
        self.newest_post_id = None;
        self.pagination = PaginationState::Exhausted;
        self.newer_pagination = PaginationState::Exhausted;
        self.pending_jump_post_id = None;
        self.unread_divider_at = None;
        self.next_older_posts_request_id();
        self.next_newer_posts_request_id();
        self.typing_users.clear();
        self.has_limitation = false;
    }

    /// Captures the channel's `last_viewed_at` watermark so the stream renders a `New messages`
    /// divider when the channel has unread activity and a prior view timestamp.
    pub(crate) fn capture_unread_divider(&mut self, channel_id: Uuid) {
        self.unread_divider_at = self
            .channels
            .iter()
            .find(|ch| ch.id == channel_id)
            .and_then(|channel| {
                let member = self.members.get(&channel_id)?;
                let unread = compute_channel_unread(channel, member);
                (unread.has_unread && member.last_viewed_at > 0).then_some(member.last_viewed_at)
            });
    }

    /// Clears the `New messages` divider and invalidates the stream cache if it was active.
    pub(crate) const fn clear_unread_divider(&mut self) {
        if self.unread_divider_at.take().is_some() {
            self.stream.bump_revision();
        }
    }

    /// Replaces or merges the active channel's posts with a newly fetched [`PostList`] if not stale.
    pub(crate) fn apply_post_list(&mut self, page: LoadedPostPage, reset_scroll: bool) {
        if self.active_channel_id != Some(page.channel_id)
            || page.request_id != self.posts_request_id
        {
            return;
        }
        if !reset_scroll && self.is_detached_from_live_tail() {
            return;
        }
        self.insert_users(page.users);

        let fetched = extract_channel_root_posts(&page.posts);

        if reset_scroll || self.stream.posts.is_empty() {
            self.replace_channel_buffer(fetched, &page.posts, page.is_around);
        } else {
            let covers_entire_channel = page.posts.next_post_id.is_none()
                && page.posts.order.len() < usize::from(POSTS_PAGE_SIZE);
            merge_posts_into_buffer(&mut self.stream.posts, fetched, covers_entire_channel);
            self.newest_post_id = page.posts.order.first().copied().or(self.newest_post_id);
            if self.oldest_post_id.is_none() {
                self.oldest_post_id = page.posts.order.last().copied();
                self.pagination = next_pagination_state(&page.posts, self.stream.posts.len());
            }
        }

        self.stream.bump_revision();
        self.has_limitation |= page.posts.has_limitation;
        self.load_status = LoadStatus::Ready;
    }

    fn replace_channel_buffer(&mut self, mut ordered: Vec<Post>, page: &PostList, is_around: bool) {
        if !is_around
            && self.load_status == LoadStatus::LoadingMessages
            && !self.stream.posts.is_empty()
        {
            let fetched_ids: HashSet<Uuid> = ordered.iter().map(|p| p.id).collect();
            for local in self.stream.posts.drain(..) {
                if !fetched_ids.contains(&local.id) && !is_deleted_post(&local) {
                    ordered.push(local);
                }
            }
        }
        ordered.sort_by_key(|post| post.create_at);
        self.stream.posts = ordered;
        self.oldest_post_id = page.order.last().copied();
        self.newest_post_id = page.order.first().copied();
        self.pagination = next_pagination_state(page, self.stream.posts.len());
        self.newer_pagination = if is_around && page.prev_post_id.is_some() {
            PaginationState::HasMore
        } else {
            PaginationState::Exhausted
        };
        if let Some(jump_id) = self.pending_jump_post_id.take() {
            if self.stream.posts.iter().any(|p| p.id == jump_id) {
                self.stream.selected_post_id = Some(jump_id);
                self.stream.pending_scroll_to_selected.set(true);
            } else {
                self.stream.scroll_from_bottom.set(0);
                if is_around {
                    self.set_info(rust_i18n::t!("messages.jump_post_deleted").into_owned());
                }
            }
        } else {
            self.stream.scroll_from_bottom.set(0);
        }
    }

    /// Appends a newer paginated [`PostList`] (`after=` cursor) into a detached channel buffer.
    pub(crate) fn append_newer_posts(&mut self, page: LoadedPostPage) {
        if self.active_channel_id != Some(page.channel_id)
            || page.request_id != self.newer_posts_request_id
        {
            return;
        }
        self.insert_users(page.users);
        self.has_limitation |= page.posts.has_limitation;

        let prev_newest = self.newest_post_id;
        let new_newest = page.posts.order.first().copied();
        if page.posts.order.is_empty() || new_newest == prev_newest {
            self.newer_pagination = PaginationState::Exhausted;
            self.stream.bump_revision();
            return;
        }

        let newer = extract_channel_root_posts(&page.posts);
        self.stream.capture_bottom_anchor();
        let new_post_count = self
            .stream
            .merge_newer_posts(newer, MAX_CHANNEL_POSTS_BUFFER);
        if new_post_count == 0 {
            self.stream.pending_anchor.set(None);
        }

        self.newest_post_id = new_newest;
        self.newer_pagination = if page.posts.prev_post_id.is_some() {
            PaginationState::HasMore
        } else {
            PaginationState::Exhausted
        };
        self.stream.bump_revision();
        info!(
            fetched = page.posts.order.len(),
            new_posts = new_post_count,
            buffered = self.stream.posts.len(),
            newer_pagination = ?self.newer_pagination,
            "newer posts page merged"
        );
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
        } else if !self.is_detached_from_live_tail() {
            self.stream.posts.push(post);
            self.stream.posts.sort_by_key(|p| p.create_at);
        } else {
            return;
        }
        self.stream.bump_revision();
    }

    /// Returns `Some((channel_id, latest_post_id))` if a deduplicated `view_channel` read receipt
    /// should be sent (active channel at live tail, scrolled to bottom, and not yet acknowledged).
    pub(crate) fn take_pending_read_receipt(&mut self) -> Option<(Uuid, Uuid)> {
        if self.is_detached_from_live_tail()
            || self.stream.pending_anchor.get().is_some()
            || self.stream.pending_scroll_to_selected.get()
            || self.stream.scroll_from_bottom.get() != 0
        {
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
}

/// Returns `true` if `post` has been soft-deleted (`delete_at > 0`).
pub(super) fn is_deleted_post(post: &Post) -> bool {
    post.delete_at.is_some_and(|ts| ts > 0)
}

fn extract_channel_root_posts(list: &PostList) -> Vec<Post> {
    list.order
        .iter()
        .rev()
        .filter_map(|id| list.posts.get(id).cloned())
        .filter(|post| !post.is_thread_reply() && !is_deleted_post(post))
        .collect()
}

fn next_pagination_state(page: &PostList, buffered_len: usize) -> PaginationState {
    if page.order.is_empty() || buffered_len >= MAX_CHANNEL_POSTS_BUFFER {
        return PaginationState::Exhausted;
    }
    if page.next_post_id.is_some() || page.order.len() >= usize::from(POSTS_PAGE_SIZE) {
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
