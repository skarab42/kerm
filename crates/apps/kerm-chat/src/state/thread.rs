//! Open thread panel state, reply synchronization, and thread composer helpers.

use std::collections::HashSet;

use kerm_chat_api::models::{
    post::{Post, PostList},
    user::User,
};
use kerm_chat_core::{attachments::PendingAttachment, messages::is_deleted_post};
use kerm_tui::{CompletionVisibility, ComposerStyle, InlineCycleState};
use ratatui_textarea::TextArea;
use rust_i18n::t;
use uuid::Uuid;

use super::{AppState, FocusPane, MainView, Overlay, PaginationState, stream::MessageStreamState};

/// Loaded thread post page bundled for [`AppState::apply_thread_posts`].
#[derive(Debug)]
pub(crate) struct LoadedThreadPage {
    pub(crate) channel_id: Uuid,
    pub(crate) root_post_id: Uuid,
    pub(crate) request_id: u64,
    pub(crate) is_older_page: bool,
    pub(crate) posts: PostList,
    pub(crate) users: Vec<User>,
}

/// Snapshot of an in-flight thread reply so failure preserves the composer for retry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InFlightThreadReply {
    pub(crate) message: String,
    pub(crate) attachments: Vec<PendingAttachment>,
}

/// State for an open thread panel (root post, chronological replies, and dedicated composer).
#[derive(Debug)]
pub(crate) struct ThreadState {
    pub(crate) root_post_id: Uuid,
    pub(crate) channel_id: Uuid,
    pub(crate) stream: MessageStreamState,
    pub(crate) pagination: PaginationState,
    pub(crate) oldest_reply_id: Option<Uuid>,
    pub(crate) loading: bool,
    pub(crate) request_id: u64,
    pub(crate) older_request_id: u64,
    pub(crate) pending_select_post_id: Option<Uuid>,
    pub(crate) pending_select_pages: u8,
    pub(crate) composer: TextArea<'static>,
    pub(crate) completion_visibility: CompletionVisibility,
    pub(crate) inline_cycle: InlineCycleState,
    pub(crate) pending_attachments: Vec<PendingAttachment>,
    pub(crate) in_flight_reply: Option<InFlightThreadReply>,
    pub(crate) last_marked_read_at: Option<u64>,
}

impl ThreadState {
    /// Returns the number of replies (all posts except the root post).
    #[must_use]
    pub(crate) fn reply_count(&self) -> usize {
        self.stream
            .buffer
            .posts
            .iter()
            .filter(|p| p.id != self.root_post_id)
            .count()
    }

    /// Returns the root post (always the first entry if present).
    #[must_use]
    pub(crate) fn root_post(&self) -> Option<&Post> {
        self.stream
            .buffer
            .posts
            .iter()
            .find(|p| p.id == self.root_post_id)
            .or_else(|| self.stream.buffer.posts.first())
    }

    /// Returns the latest `create_at` timestamp in milliseconds across all loaded thread posts.
    #[must_use]
    pub(crate) fn latest_timestamp_ms(&self) -> u64 {
        self.stream
            .buffer
            .posts
            .iter()
            .map(|p| p.create_at)
            .max()
            .unwrap_or(0)
    }

    /// Returns `true` if the given request parameters match this open thread and request ID.
    #[must_use]
    pub(crate) const fn matches_request(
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

    fn apply_page(&mut self, posts: PostList, is_older_page: bool) {
        let was_loading = self.loading;
        let prev_oldest = self.oldest_reply_id;
        let incoming: Vec<Post> = posts
            .posts
            .into_values()
            .filter(|p| !is_deleted_post(p))
            .collect();
        if is_older_page {
            self.merge_older_posts(incoming);
        } else {
            self.merge_refresh(incoming, posts.has_next);
        }
        self.oldest_reply_id = self
            .stream
            .buffer
            .posts
            .iter()
            .find(|p| p.id != self.root_post_id)
            .map(|p| p.id);
        if is_older_page
            || (was_loading || prev_oldest.is_none()) && self.pagination != PaginationState::Loading
        {
            let advanced = !is_older_page || self.oldest_reply_id != prev_oldest;
            self.pagination = if posts.has_next && self.oldest_reply_id.is_some() && advanced {
                PaginationState::HasMore
            } else {
                PaginationState::Exhausted
            };
        }
        if !is_older_page {
            self.loading = false;
        }
        self.resolve_pending_select();
        self.stream.bump_revision();
    }

    /// Selects `pending_select_post_id` once loaded, or clears it when pagination is exhausted.
    fn resolve_pending_select(&mut self) {
        let Some(target_id) = self.pending_select_post_id else {
            return;
        };
        if self.stream.buffer.posts.iter().any(|p| p.id == target_id) {
            self.pending_select_post_id = None;
            self.pending_select_pages = 0;
            self.stream.selected_post_id = Some(target_id);
            self.stream.pending_scroll_to_selected.set(true);
        } else if self.pagination == PaginationState::Exhausted {
            self.pending_select_post_id = None;
            self.pending_select_pages = 0;
        }
    }

    /// Sorts thread posts root-first, then chronologically by `create_at`.
    fn sort_posts(&mut self) {
        let root_id = self.root_post_id;
        self.stream
            .buffer
            .posts
            .sort_by_key(|post| (post.id != root_id, post.create_at));
    }

    /// Prepends older thread posts without duplicates and sorts root-first chronologically.
    fn merge_older_posts(&mut self, incoming: Vec<Post>) {
        for post in incoming {
            if !self.stream.buffer.posts.iter().any(|p| p.id == post.id) {
                self.stream.buffer.posts.push(post);
            }
        }
        self.sort_posts();
    }

    /// Merges a refreshed newest thread page while preserving older paginated replies.
    fn merge_refresh(&mut self, incoming: Vec<Post>, has_next: bool) {
        if incoming.is_empty() {
            return;
        }
        let root_id = self.root_post_id;
        let incoming_ids: HashSet<Uuid> = incoming.iter().map(|p| p.id).collect();
        let window_start = if has_next {
            incoming
                .iter()
                .filter(|p| p.id != root_id)
                .map(|p| p.create_at)
                .min()
                .unwrap_or(u64::MAX)
        } else {
            0
        };
        self.stream.buffer.posts.retain(|post| {
            post.id == root_id || post.create_at < window_start || incoming_ids.contains(&post.id)
        });
        for post in incoming {
            if let Some(existing) = self
                .stream
                .buffer
                .posts
                .iter_mut()
                .find(|p| p.id == post.id)
            {
                *existing = post;
            } else {
                self.stream.buffer.posts.push(post);
            }
        }
        self.sort_posts();
    }
}

impl AppState {
    /// Allocates a new monotonic request ID for thread post loads.
    pub(crate) const fn next_thread_request_id(&mut self) -> u64 {
        self.thread_request_id = self.thread_request_id.wrapping_add(1);
        self.thread_request_id
    }

    /// Returns `true` if the open thread panel is currently loading its replies.
    #[must_use]
    pub(crate) fn is_thread_loading(&self) -> bool {
        self.thread.as_deref().is_some_and(|thread| thread.loading)
    }

    /// Opens the thread for `root_post` and focuses the dedicated thread reply composer.
    pub(crate) fn open_thread(&mut self, channel_id: Uuid, root_post: Post) -> u64 {
        let request_id = self.next_thread_request_id();
        let root_post_id = root_post.id;
        let placeholder = t!("thread.reply_placeholder").into_owned();
        let composer = kerm_tui::new_composer_textarea(ComposerStyle::new(
            &self.theme,
            &placeholder,
            self.overlay == Overlay::None,
        ));

        self.thread = Some(Box::new(ThreadState {
            root_post_id,
            channel_id,
            stream: MessageStreamState::with_posts(vec![root_post]),
            pagination: PaginationState::Exhausted,
            oldest_reply_id: None,
            loading: true,
            request_id,
            older_request_id: 0,
            pending_select_post_id: None,
            pending_select_pages: 0,
            composer,
            completion_visibility: CompletionVisibility::Visible,
            inline_cycle: InlineCycleState::default(),
            pending_attachments: Vec::new(),
            in_flight_reply: None,
            last_marked_read_at: None,
        }));
        self.focus = FocusPane::ThreadComposer;
        self.restore_thread_draft(channel_id, root_post_id);
        self.sync_composer_focus();
        request_id
    }

    /// Closes the open thread panel and restores focus to `Messages` if it was inside the thread.
    pub(crate) fn close_thread(&mut self) {
        self.thread = None;
        if self.editing_post.is_some_and(|e| e.in_thread) {
            self.editing_post = None;
        }
        if matches!(
            self.focus,
            FocusPane::ThreadMessages | FocusPane::ThreadComposer
        ) {
            self.focus = if self.main_view == MainView::Threads {
                FocusPane::ThreadsList
            } else {
                FocusPane::Messages
            };
        }
        self.sync_composer_focus();
    }

    /// Applies a loaded thread `PostList` if it matches the open thread and request ID.
    pub(crate) fn apply_thread_posts(&mut self, page: LoadedThreadPage) -> bool {
        let Some(thread) = self.thread.as_deref_mut() else {
            return false;
        };
        if !thread.matches_request(
            page.channel_id,
            page.root_post_id,
            page.request_id,
            page.is_older_page,
        ) {
            return false;
        }
        thread.apply_page(page.posts, page.is_older_page);
        self.insert_users(page.users);
        self.sync_open_thread_reply_count();
        true
    }

    /// Inserts or updates a post in the open thread (reply or root) and syncs the root reply count.
    pub(crate) fn upsert_thread_reply(&mut self, post: Post) {
        let Some(thread) = self.thread.as_deref_mut() else {
            return;
        };
        if thread.channel_id != post.channel_id
            || thread.root_post_id != post.root_id.unwrap_or(post.id)
        {
            return;
        }

        if is_deleted_post(&post) {
            if thread.root_post_id == post.id {
                self.close_thread();
                return;
            }
            if !thread.stream.remove_post(post.id) {
                return;
            }
        } else {
            if let Some(existing) = thread
                .stream
                .buffer
                .posts
                .iter_mut()
                .find(|p| p.id == post.id)
            {
                *existing = post;
            } else {
                thread.stream.buffer.posts.push(post);
                thread.sort_posts();
                thread.stream.scroll_from_bottom.set(0);
            }
            thread.stream.bump_revision();
        }

        self.sync_open_thread_reply_count();
    }

    pub(super) fn sync_open_thread_reply_count(&mut self) {
        let Some(thread) = self.thread.as_deref() else {
            return;
        };
        let root_id = thread.root_post_id;
        let loaded = u64::try_from(thread.reply_count()).unwrap_or(u64::MAX);
        let is_exact = thread.pagination == PaginationState::Exhausted;
        if let Some(root) = self
            .stream
            .buffer
            .posts
            .iter_mut()
            .find(|p| p.id == root_id)
        {
            let next = if is_exact {
                loaded
            } else {
                root.reply_count.max(loaded)
            };
            if root.reply_count != next {
                root.reply_count = next;
                self.stream.bump_revision();
            }
        }
    }
}
