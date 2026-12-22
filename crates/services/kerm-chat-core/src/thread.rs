//! Headless thread session state, pagination, reply merge, and read-watermark tracking.

mod merge;
#[cfg(test)]
mod tests;

use kerm_chat_api::models::{
    post::{Post, PostList},
    user::User,
};
use uuid::Uuid;

use self::merge::{
    cap_thread_buffer, latest_timestamp_ms, merge_older_posts, merge_refresh,
    non_ephemeral_replies, sort_thread_posts, sync_root_reply_count,
};
pub use crate::model::MAX_THREAD_POSTS_BUFFER;
use crate::{
    attachments::PendingAttachment,
    domain::PaginationState,
    messages::{PostBuffer, is_deleted_post},
};

/// Maximum number of upward pagination pages fetched while searching for a jump-to-reply target.
pub const MAX_PENDING_SELECT_PAGES: u8 = 20;

/// Loaded thread post page bundled for thread state application.
#[derive(Debug)]
pub struct LoadedThreadPage {
    /// Channel containing the thread.
    pub channel_id: Uuid,
    /// Root post ID of the thread.
    pub root_post_id: Uuid,
    /// Monotonic request ID fencing stale responses.
    pub request_id: u64,
    /// `true` when this page was fetched via upward pagination (`fromPost`).
    pub is_older_page: bool,
    /// Server post page payload.
    pub posts: PostList,
    /// Newly resolved author profiles.
    pub users: Vec<User>,
}

/// Snapshot of an in-flight thread reply so failure preserves the composer for retry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InFlightThreadReply {
    /// Trimmed reply body submitted to the server.
    pub message: String,
    /// Pending attachments submitted alongside the reply.
    pub attachments: Vec<PendingAttachment>,
}

/// Outcome of upserting a single post event into an open thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadUpsertOutcome {
    /// Post did not belong to this thread or was already absent on delete.
    Ignored,
    /// Thread root post was soft-deleted; caller should close the thread panel.
    RootDeleted,
    /// A reply was removed from the buffer.
    Deleted,
    /// An existing post in the thread was updated in place.
    Updated,
    /// A new reply was appended and sorted into the thread.
    Inserted,
}

/// Headless state for an open thread session (pagination, jump-select, watermark, in-flight reply).
#[derive(Debug)]
pub struct ThreadSession {
    /// Root post ID of the open thread.
    pub root_post_id: Uuid,
    /// Channel ID containing the thread.
    pub channel_id: Uuid,
    /// Upward reply pagination state.
    pub pagination: PaginationState,
    /// Oldest loaded reply ID used as the `fromPost` cursor for upward pagination.
    pub oldest_reply_id: Option<Uuid>,
    /// `true` while the initial thread load is in flight.
    pub loading: bool,
    /// Request ID for the initial/refresh thread fetch.
    pub request_id: u64,
    /// Request ID for the active upward pagination fetch.
    pub older_request_id: u64,
    /// Target reply ID waiting to be selected once loaded by pagination.
    pub pending_select_post_id: Option<Uuid>,
    /// Number of upward pagination pages already fetched for `pending_select_post_id`.
    pub pending_select_pages: u8,
    /// Attachments staged for the next thread reply.
    pub pending_attachments: Vec<PendingAttachment>,
    /// Currently submitted thread reply awaiting server confirmation.
    pub in_flight_reply: Option<InFlightThreadReply>,
    /// Highest thread timestamp already acknowledged as read to the server.
    pub last_marked_read_at: Option<u64>,
    /// `true` when older replies were evicted or withheld by [`MAX_THREAD_POSTS_BUFFER`].
    pub truncated: bool,
}

impl ThreadSession {
    /// Creates a new loading thread session for `(channel_id, root_post_id)`.
    #[must_use]
    pub const fn new(channel_id: Uuid, root_post_id: Uuid, request_id: u64) -> Self {
        Self {
            root_post_id,
            channel_id,
            pagination: PaginationState::Exhausted,
            oldest_reply_id: None,
            loading: true,
            request_id,
            older_request_id: 0,
            pending_select_post_id: None,
            pending_select_pages: 0,
            pending_attachments: Vec::new(),
            in_flight_reply: None,
            last_marked_read_at: None,
            truncated: false,
        }
    }

    /// Returns the number of non-ephemeral replies (excluding the root post).
    #[must_use]
    pub fn reply_count(&self, buffer: &PostBuffer) -> usize {
        non_ephemeral_replies(buffer, self.root_post_id).count()
    }

    /// Returns the root post (always the first entry if present).
    #[must_use]
    pub fn root_post<'a>(&self, buffer: &'a PostBuffer) -> Option<&'a Post> {
        buffer
            .posts
            .iter()
            .find(|p| p.id == self.root_post_id)
            .or_else(|| buffer.posts.first())
    }

    /// Returns the latest `create_at` timestamp in milliseconds across non-ephemeral thread posts.
    #[must_use]
    pub fn latest_timestamp_ms(&self, buffer: &PostBuffer) -> u64 {
        latest_timestamp_ms(buffer)
    }

    /// Returns `true` if the given request parameters match this open thread and request ID.
    #[must_use]
    pub const fn matches_request(
        &self,
        channel_id: Uuid,
        root_post_id: Uuid,
        request_id: u64,
        is_older_page: bool,
    ) -> bool {
        let expected = if is_older_page {
            self.older_request_id
        } else {
            self.request_id
        };
        self.channel_id.as_u128() == channel_id.as_u128()
            && self.root_post_id.as_u128() == root_post_id.as_u128()
            && expected == request_id
    }

    /// Clears any pending jump-to-reply target and page counter.
    pub const fn clear_pending_select(&mut self) {
        self.pending_select_post_id = None;
        self.pending_select_pages = 0;
    }

    /// Merges a loaded thread page into `buffer`, updating pagination and resolving any pending
    /// jump-to-reply selection. Returns `Some(post_id)` when `pending_select_post_id` was found.
    pub fn apply_page(
        &mut self,
        buffer: &mut PostBuffer,
        posts: PostList,
        is_older_page: bool,
    ) -> Option<Uuid> {
        let was_loading = self.loading;
        let prev_oldest = self.oldest_reply_id;
        let incoming: Vec<Post> = posts
            .posts
            .into_values()
            .filter(|p| !is_deleted_post(p))
            .collect();
        let trimmed = if is_older_page {
            merge_older_posts(buffer, self.root_post_id, incoming, MAX_THREAD_POSTS_BUFFER)
        } else {
            merge_refresh(
                buffer,
                self.root_post_id,
                incoming,
                posts.has_next,
                MAX_THREAD_POSTS_BUFFER,
            )
        };
        let has_capacity = buffer.posts.len() < MAX_THREAD_POSTS_BUFFER;
        if !is_older_page && !posts.has_next {
            self.truncated = trimmed;
        } else {
            self.truncated |= trimmed || (posts.has_next && !has_capacity);
        }
        self.sync_oldest_reply_id(buffer);
        if is_older_page
            || (was_loading || prev_oldest.is_none()) && self.pagination != PaginationState::Loading
        {
            let advanced = !is_older_page || self.oldest_reply_id != prev_oldest;
            self.pagination =
                if posts.has_next && self.oldest_reply_id.is_some() && advanced && has_capacity {
                    PaginationState::HasMore
                } else {
                    PaginationState::Exhausted
                };
        }
        if !is_older_page {
            self.loading = false;
        }
        self.resolve_pending_select(buffer)
    }

    /// Rolls back loading/pagination state after a matching thread fetch fails.
    /// Returns `true` when an upward pagination load failed (caller may refresh display).
    pub fn apply_load_failed(&mut self, is_older_page: bool) -> bool {
        if is_older_page {
            self.pagination = PaginationState::HasMore;
            self.clear_pending_select();
            true
        } else {
            self.loading = false;
            if self.pagination != PaginationState::Loading {
                self.clear_pending_select();
            }
            false
        }
    }

    /// Starts an upward pagination load (`fromPost`), returning `Some(oldest_reply_id)` if ready.
    pub const fn begin_older_page(&mut self, request_id: u64) -> Option<Uuid> {
        let Some(from_post) = self.oldest_reply_id else {
            return None;
        };
        self.pagination = PaginationState::Loading;
        self.older_request_id = request_id;
        Some(from_post)
    }

    /// Advances the pending jump-to-reply pagination budget if another older page should be fetched.
    /// Clears `pending_select_post_id` if [`MAX_PENDING_SELECT_PAGES`] has been reached.
    pub fn advance_pending_select_page(&mut self) -> bool {
        if self.pending_select_post_id.is_none() || self.pagination != PaginationState::HasMore {
            return false;
        }
        if self.pending_select_pages >= MAX_PENDING_SELECT_PAGES {
            self.clear_pending_select();
            return false;
        }
        self.pending_select_pages += 1;
        true
    }

    /// Advances the `last_marked_read_at` watermark when loaded replies are newer than previously
    /// acknowledged, returning the new timestamp to send to the server.
    pub fn next_mark_read_timestamp(&mut self, buffer: &PostBuffer) -> Option<u64> {
        if self.reply_count(buffer) == 0 {
            return None;
        }
        let timestamp_ms = self.latest_timestamp_ms(buffer);
        if timestamp_ms == 0 || timestamp_ms <= self.last_marked_read_at.unwrap_or(0) {
            return None;
        }
        self.last_marked_read_at = Some(timestamp_ms);
        Some(timestamp_ms)
    }

    /// Advances `last_marked_read_at` monotonically when `timestamp_ms` exceeds the current watermark.
    pub fn record_marked_read(&mut self, timestamp_ms: u64) {
        if timestamp_ms > self.last_marked_read_at.unwrap_or(0) {
            self.last_marked_read_at = Some(timestamp_ms);
        }
    }

    /// Inserts, updates, or deletes a single post belonging to this thread in `buffer`,
    /// keeping `oldest_reply_id` synchronized.
    pub fn upsert_post(&mut self, buffer: &mut PostBuffer, post: Post) -> ThreadUpsertOutcome {
        if self.channel_id != post.channel_id
            || self.root_post_id != post.root_id.unwrap_or(post.id)
        {
            return ThreadUpsertOutcome::Ignored;
        }
        if is_deleted_post(&post) {
            if self.root_post_id == post.id {
                return ThreadUpsertOutcome::RootDeleted;
            }
            return if self.remove_reply(buffer, post.id) {
                ThreadUpsertOutcome::Deleted
            } else {
                ThreadUpsertOutcome::Ignored
            };
        }
        let outcome = if let Some(existing) = buffer.posts.iter_mut().find(|p| p.id == post.id) {
            *existing = post;
            ThreadUpsertOutcome::Updated
        } else {
            buffer.posts.push(post);
            sort_thread_posts(buffer, self.root_post_id);
            self.truncated |= cap_thread_buffer(buffer, self.root_post_id, MAX_THREAD_POSTS_BUFFER);
            ThreadUpsertOutcome::Inserted
        };
        self.sync_oldest_reply_id(buffer);
        outcome
    }

    /// Removes a reply with `post_id` from `buffer` and refreshes `oldest_reply_id`.
    /// Returns `true` when a reply was removed.
    pub fn remove_reply(&mut self, buffer: &mut PostBuffer, post_id: Uuid) -> bool {
        if post_id == self.root_post_id || !buffer.remove(post_id) {
            return false;
        }
        self.sync_oldest_reply_id(buffer);
        true
    }

    /// Synchronizes the root post's `reply_count` inside `channel_buffer` from `thread_buffer`.
    /// Returns `true` when the root post's `reply_count` changed.
    pub fn sync_root_reply_count(
        &self,
        thread_buffer: &PostBuffer,
        channel_buffer: &mut PostBuffer,
    ) -> bool {
        let is_exact = self.pagination == PaginationState::Exhausted && !self.truncated;
        sync_root_reply_count(self.root_post_id, is_exact, thread_buffer, channel_buffer)
    }

    fn sync_oldest_reply_id(&mut self, buffer: &PostBuffer) {
        self.oldest_reply_id = non_ephemeral_replies(buffer, self.root_post_id)
            .next()
            .map(|p| p.id);
    }

    fn resolve_pending_select(&mut self, buffer: &PostBuffer) -> Option<Uuid> {
        let target_id = self.pending_select_post_id?;
        if buffer.posts.iter().any(|p| p.id == target_id) {
            self.clear_pending_select();
            Some(target_id)
        } else {
            if self.pagination == PaginationState::Exhausted {
                self.clear_pending_select();
            }
            None
        }
    }
}
