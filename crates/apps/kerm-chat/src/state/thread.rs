//! Open thread panel state, reply synchronization, and thread composer helpers.

use kerm_chat_api::models::{
    post::{Post, PostList},
    user::User,
};
use kerm_tui::Theme;
use ratatui::style::Style;
use ratatui_textarea::TextArea;
use rust_i18n::t;
use uuid::Uuid;

use super::{
    AppState, FocusPane, Overlay, PaginationState, set_composer_cursor, stream::MessageStreamState,
};
use crate::attachments::PendingAttachment;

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
    pub(crate) composer: TextArea<'static>,
    pub(crate) pending_attachments: Vec<PendingAttachment>,
}

impl ThreadState {
    /// Returns the number of replies (all posts except the root post).
    #[must_use]
    pub(crate) fn reply_count(&self) -> usize {
        self.stream
            .posts
            .iter()
            .filter(|post| post.id != self.root_post_id)
            .count()
    }

    /// Returns the root post (always the first entry if present).
    #[must_use]
    pub(crate) fn root_post(&self) -> Option<&Post> {
        self.stream
            .posts
            .iter()
            .find(|post| post.id == self.root_post_id)
            .or_else(|| self.stream.posts.first())
    }

    /// Returns the latest `create_at` timestamp in milliseconds across all loaded thread posts.
    #[must_use]
    pub(crate) fn latest_timestamp_ms(&self) -> u64 {
        self.stream
            .posts
            .iter()
            .map(|post| post.create_at)
            .max()
            .unwrap_or(0)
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
        let mut composer = TextArea::default();
        configure_thread_composer(&mut composer, &self.theme, self.overlay == Overlay::None);

        self.thread = Some(Box::new(ThreadState {
            root_post_id,
            channel_id,
            stream: MessageStreamState::with_posts(vec![root_post]),
            pagination: PaginationState::Exhausted,
            oldest_reply_id: None,
            loading: true,
            request_id,
            composer,
            pending_attachments: Vec::new(),
        }));
        self.focus = FocusPane::ThreadComposer;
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
            self.focus = FocusPane::Messages;
        }
        self.sync_composer_focus();
    }

    /// Applies a loaded thread `PostList` if it matches the currently open thread and request ID.
    pub(crate) fn apply_thread_posts(&mut self, page: LoadedThreadPage) {
        self.insert_users(page.users);
        let Some(thread) = self.thread.as_deref_mut() else {
            return;
        };
        if thread.channel_id != page.channel_id
            || thread.root_post_id != page.root_post_id
            || thread.request_id != page.request_id
        {
            return;
        }

        let incoming: Vec<Post> = page
            .posts
            .posts
            .into_values()
            .filter(|p| p.delete_at.is_none_or(|ts| ts == 0))
            .collect();
        if page.is_older_page {
            for post in incoming {
                if !thread.stream.posts.iter().any(|p| p.id == post.id) {
                    thread.stream.posts.push(post);
                }
            }
            thread
                .stream
                .posts
                .sort_by_key(|post| (post.id != page.root_post_id, post.create_at));
        } else if !incoming.is_empty() {
            let mut posts = incoming;
            posts.sort_by_key(|post| (post.id != page.root_post_id, post.create_at));
            thread.stream.posts = posts;
        }
        thread.oldest_reply_id = thread
            .stream
            .posts
            .iter()
            .find(|p| p.id != page.root_post_id)
            .map(|p| p.id);
        thread.pagination = if page.posts.has_next && thread.oldest_reply_id.is_some() {
            PaginationState::HasMore
        } else {
            PaginationState::Exhausted
        };
        thread.loading = false;
        thread.stream.posts_revision = thread.stream.posts_revision.wrapping_add(1);

        let reply_count = thread.reply_count();
        self.sync_root_reply_count(page.root_post_id, reply_count);
    }

    /// Inserts or updates a post in the open thread (reply or root) and syncs the root reply count.
    pub(crate) fn upsert_thread_reply(&mut self, post: Post) {
        let Some(thread) = self.thread.as_deref_mut() else {
            return;
        };
        if thread.channel_id != post.channel_id {
            return;
        }
        let target_root = post.root_id.unwrap_or(post.id);
        if thread.root_post_id != target_root {
            return;
        }

        if let Some(existing) = thread.stream.posts.iter_mut().find(|p| p.id == post.id) {
            *existing = post;
        } else {
            thread.stream.posts.push(post);
            thread
                .stream
                .posts
                .sort_by_key(|p| (p.id != thread.root_post_id, p.create_at));
            thread.stream.scroll_from_bottom = 0;
        }
        thread.stream.posts_revision = thread.stream.posts_revision.wrapping_add(1);

        let reply_count = thread.reply_count();
        let root_id = thread.root_post_id;
        self.sync_root_reply_count(root_id, reply_count);
    }

    /// Resets the thread composer buffer while preserving theme styling and focus cursor.
    pub(crate) fn clear_thread_composer(&mut self) {
        let focused = self.focus == FocusPane::ThreadComposer && self.overlay == Overlay::None;
        let theme = &self.theme;
        if let Some(thread) = self.thread.as_deref_mut() {
            let mut fresh = TextArea::default();
            configure_thread_composer(&mut fresh, theme, focused);
            thread.composer = fresh;
        }
    }

    /// Replaces the thread composer text with `text` (used when entering in-thread edit mode).
    pub(crate) fn replace_thread_composer_text(&mut self, text: &str) {
        let focused = self.focus == FocusPane::ThreadComposer && self.overlay == Overlay::None;
        let theme = &self.theme;
        if let Some(thread) = self.thread.as_deref_mut() {
            let mut fresh = TextArea::default();
            configure_thread_composer(&mut fresh, theme, focused);
            fresh.insert_str(text);
            thread.composer = fresh;
        }
    }

    /// Refreshes the thread composer placeholder/colors and cursor visibility.
    pub(crate) fn sync_thread_composer(&mut self) {
        let focused = self.focus == FocusPane::ThreadComposer && self.overlay == Overlay::None;
        let theme = &self.theme;
        if let Some(thread) = self.thread.as_deref_mut() {
            configure_thread_composer(&mut thread.composer, theme, focused);
            thread.stream.posts_revision = thread.stream.posts_revision.wrapping_add(1);
        }
    }

    /// Moves selection in the open thread stream by `delta` and keeps it visible.
    pub(crate) fn move_selected_thread_post(&mut self, delta: isize) {
        let view_h = self.layout.get().thread_stream.height;
        if let Some(thread) = self.thread.as_deref_mut() {
            thread.stream.move_selection(delta);
            thread.stream.ensure_selection_visible(view_h);
        }
    }

    /// Selects the thread post rendered at terminal row `screen_y`.
    pub(crate) fn select_thread_post_at_screen_row(&mut self, screen_y: u16) -> bool {
        let regions = self.layout.get();
        self.thread.as_deref_mut().is_some_and(|thread| {
            thread.stream.select_at_screen_row(
                screen_y,
                regions.thread_stream.y,
                regions.thread_stream_top_line,
            )
        })
    }

    /// Scrolls the open thread message stream up (older) by `lines`.
    pub(crate) fn scroll_thread_up(&mut self, lines: u16) {
        if let Some(thread) = self.thread.as_deref_mut() {
            let cap = thread.stream.last_max_scroll.get();
            thread.stream.scroll_from_bottom = thread
                .stream
                .scroll_from_bottom
                .saturating_add(lines)
                .min(cap);
        }
    }

    /// Scrolls the open thread message stream down (newer) by `lines`.
    pub(crate) fn scroll_thread_down(&mut self, lines: u16) {
        if let Some(thread) = self.thread.as_deref_mut() {
            thread.stream.scroll_from_bottom =
                thread.stream.scroll_from_bottom.saturating_sub(lines);
        }
    }

    /// Jumps the open thread message stream to the latest reply at the bottom.
    pub(crate) fn scroll_thread_to_bottom(&mut self) {
        if let Some(thread) = self.thread.as_deref_mut() {
            thread.stream.scroll_from_bottom = 0;
            thread.stream.selected_post_id = None;
        }
    }

    pub(super) fn sync_root_reply_count(&mut self, root_post_id: Uuid, reply_count: usize) {
        let count_u64 = u64::try_from(reply_count).unwrap_or(u64::MAX);
        if let Some(root) = self.posts.iter_mut().find(|p| p.id == root_post_id)
            && root.reply_count != count_u64
        {
            root.reply_count = count_u64;
            self.posts_revision = self.posts_revision.wrapping_add(1);
        }
    }
}

fn configure_thread_composer(composer: &mut TextArea<'static>, theme: &Theme, focused: bool) {
    composer.set_placeholder_text(t!("thread.reply_placeholder").into_owned());
    composer.set_placeholder_style(Style::default().fg(theme.text_muted));
    composer.set_cursor_line_style(Style::default());
    composer.set_style(Style::default().fg(theme.text));
    set_composer_cursor(composer, theme, focused);
}
