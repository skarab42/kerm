//! Post stream buffer, bidirectional pagination, and read receipts on [`AppState`].

use kerm_chat_api::models::{
    channel::compute_channel_unread,
    post::{Post, PostList},
};
use kerm_chat_core::{
    messages::{
        extract_channel_root_posts, is_deleted_post, next_pagination_state, rollback_read_receipt,
    },
    thread::ThreadUpsertOutcome,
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
        let cleared_post = self.editing_post.take().is_some_and(|e| !e.in_thread);
        let cleared_scheduled = self
            .editing_scheduled
            .take_if(|e| e.root_id.is_none())
            .is_some();
        if cleared_post || cleared_scheduled {
            self.clear_composer();
        }
        self.pending_attachments.clear();
        self.pending_broadcast_check = None;
        self.next_broadcast_check_request_id();
        self.drafts.protected_channel_draft = None;
        self.stream.reset();
        self.oldest_post_id = None;
        self.newest_post_id = None;
        self.pagination = PaginationState::Exhausted;
        self.newer_pagination = PaginationState::Exhausted;
        self.pending_jump_post_id = None;
        self.unread_divider_at = None;
        self.suppress_channel_read_receipt = false;
        self.next_older_posts_request_id();
        self.next_newer_posts_request_id();
        self.typing.clear();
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
        self.suppress_channel_read_receipt = false;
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

        if reset_scroll || self.stream.buffer.posts.is_empty() {
            self.replace_channel_buffer(fetched, &page.posts, page.is_around);
        } else {
            let covers_entire_channel = page.posts.next_post_id.is_none()
                && page.posts.order.len() < usize::from(POSTS_PAGE_SIZE);
            self.stream.buffer.merge_live_page(
                fetched,
                covers_entire_channel,
                MAX_CHANNEL_POSTS_BUFFER,
            );
            self.newest_post_id = page.posts.order.first().copied().or(self.newest_post_id);
            if self.oldest_post_id.is_none() {
                self.oldest_post_id = page.posts.order.last().copied();
                self.pagination =
                    next_pagination_state(&page.posts, self.stream.buffer.posts.len());
            }
        }

        self.stream.bump_revision();
        self.has_limitation |= page.posts.has_limitation;
        self.load_status = LoadStatus::Ready;
    }

    fn replace_channel_buffer(&mut self, fetched: Vec<Post>, page: &PostList, is_around: bool) {
        let preserve_local = !is_around && self.load_status == LoadStatus::LoadingMessages;
        self.stream
            .buffer
            .replace_from_page(fetched, preserve_local);
        self.oldest_post_id = page.order.last().copied();
        self.newest_post_id = page.order.first().copied();
        self.pagination = next_pagination_state(page, self.stream.buffer.posts.len());
        self.newer_pagination = if is_around && page.prev_post_id.is_some() {
            PaginationState::HasMore
        } else {
            PaginationState::Exhausted
        };
        if let Some(jump_id) = self.pending_jump_post_id.take() {
            if self.stream.buffer.posts.iter().any(|p| p.id == jump_id) {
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
            .buffer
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
            buffered = self.stream.buffer.posts.len(),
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

        let new_post_count = self
            .stream
            .buffer
            .prepend_older_page(&page.posts, MAX_CHANNEL_POSTS_BUFFER);
        self.oldest_post_id = if self.stream.buffer.posts.len() >= MAX_CHANNEL_POSTS_BUFFER {
            self.stream
                .buffer
                .posts
                .iter()
                .find(|post| !post.is_ephemeral())
                .map(|post| post.id)
        } else {
            new_oldest
        };
        self.pagination = next_pagination_state(&page.posts, self.stream.buffer.posts.len());
        self.stream.bump_revision();
        info!(
            fetched = page.posts.order.len(),
            new_posts = new_post_count,
            buffered = self.stream.buffer.posts.len(),
            pagination = ?self.pagination,
            "older posts page merged"
        );
    }

    /// Inserts or updates an inline ephemeral post in the active channel or matching open thread.
    ///
    /// Returns `true` when the post was inserted or updated in a visible stream.
    pub(crate) fn inject_ephemeral_post(&mut self, post: Post) -> bool {
        if let Some(root_post_id) = post.root_id {
            let Some(thread) = self.thread.as_deref_mut() else {
                return false;
            };
            if thread.session.channel_id != post.channel_id
                || thread.session.root_post_id != root_post_id
            {
                return false;
            }
            let outcome = thread.session.upsert_post(&mut thread.stream.buffer, post);
            if matches!(
                outcome,
                ThreadUpsertOutcome::Inserted | ThreadUpsertOutcome::Updated
            ) {
                thread.stream.bump_revision();
                return true;
            }
            return false;
        }
        if self.active_channel_id != Some(post.channel_id) || self.is_detached_from_live_tail() {
            return false;
        }
        if self.stream.buffer.upsert(post, true) {
            self.stream.bump_revision();
            return true;
        }
        false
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
            .is_some_and(|t| t.session.root_post_id == post.id)
        {
            self.upsert_thread_reply(post.clone());
        }
        let allow_insert = !self.is_detached_from_live_tail();
        if self.stream.buffer.upsert(post, allow_insert) {
            self.stream.bump_revision();
        }
    }

    /// Returns `Some((channel_id, latest_post_id))` if a deduplicated `view_channel` read receipt
    /// should be sent (active channel at live tail, scrolled to bottom, and not yet acknowledged).
    pub(crate) fn take_pending_read_receipt(&mut self) -> Option<(Uuid, Uuid)> {
        if self.suppress_channel_read_receipt
            || self.is_detached_from_live_tail()
            || self.stream.pending_anchor.get().is_some()
            || self.stream.pending_scroll_to_selected.get()
            || self.stream.scroll_from_bottom.get() != 0
        {
            return None;
        }
        let channel_id = self.active_channel_id?;
        self.stream
            .buffer
            .take_pending_read_receipt(channel_id, &mut self.last_viewed_post)
    }

    /// Rolls back an optimistic read-receipt entry when `view_channel` fails.
    pub(crate) fn rollback_read_receipt(&mut self, channel_id: Uuid, post_id: Uuid) {
        rollback_read_receipt(&mut self.last_viewed_post, channel_id, post_id);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use kerm_chat_api::models::post::{Post, PostList};
    use serde_json::json;
    use uuid::Uuid;

    use crate::state::{AppState, LoadedPostPage, MAX_CHANNEL_POSTS_BUFFER, PaginationState};

    fn make_post(channel_id: Uuid, id: u128, create_at: u64) -> Result<Post, serde_json::Error> {
        serde_json::from_value(json!({
            "id": Uuid::from_u128(id),
            "channel_id": channel_id,
            "user_id": Uuid::from_u128(10),
            "message": format!("post {id}"),
            "create_at": create_at,
        }))
    }

    #[test]
    fn prepend_older_posts_syncs_oldest_post_id_at_buffer_cap() -> Result<(), serde_json::Error> {
        let mut state = AppState::new(kerm_tui::ThemePreset::default());
        let channel_id = Uuid::from_u128(100);
        state.active_channel_id = Some(channel_id);
        let req_id = state.next_older_posts_request_id();

        let existing_count = MAX_CHANNEL_POSTS_BUFFER - 10;
        let older_count = 50_u128;
        state.stream.buffer.posts = (older_count + 1..=older_count + existing_count as u128)
            .map(|i| make_post(channel_id, i, u64::try_from(i).unwrap_or(0) * 1_000))
            .collect::<Result<_, _>>()?;
        state.oldest_post_id = state.stream.buffer.posts.first().map(|p| p.id);

        let mut order = Vec::new();
        let mut posts = BTreeMap::new();
        for i in (1..=older_count).rev() {
            let post = make_post(channel_id, i, u64::try_from(i).unwrap_or(0) * 1_000)?;
            order.push(post.id);
            posts.insert(post.id, post);
        }
        let page = LoadedPostPage {
            channel_id,
            request_id: req_id,
            posts: PostList {
                order,
                posts,
                next_post_id: Some(Uuid::from_u128(999)),
                prev_post_id: None,
                has_next: true,
                has_limitation: false,
            },
            users: Vec::new(),
            is_around: false,
        };

        state.prepend_older_posts(page);
        assert_eq!(state.stream.buffer.posts.len(), MAX_CHANNEL_POSTS_BUFFER);
        assert_eq!(state.pagination, PaginationState::Exhausted);
        assert_eq!(
            state.oldest_post_id,
            state.stream.buffer.posts.first().map(|p| p.id)
        );
        assert_eq!(state.oldest_post_id, Some(Uuid::from_u128(older_count - 9)));
        Ok(())
    }
}
