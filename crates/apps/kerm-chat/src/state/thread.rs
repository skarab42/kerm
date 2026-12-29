//! Open thread panel state, reply synchronization, and thread composer helpers.

use kerm_chat_api::models::post::Post;
pub(crate) use kerm_chat_core::thread::{
    InFlightThreadReply, LoadedThreadPage, ThreadSession, ThreadUpsertOutcome,
};
use kerm_tui::{CompletionVisibility, ComposerStyle, InlineCycleState, InputHistory};
use ratatui_textarea::TextArea;
use rust_i18n::t;
use uuid::Uuid;

use super::{AppState, FocusPane, MainView, Overlay, stream::MessageStreamState};

/// State for an open thread panel (headless session, scrollable stream, and dedicated composer).
#[derive(Debug)]
pub(crate) struct ThreadState {
    pub(crate) session: ThreadSession,
    pub(crate) stream: MessageStreamState,
    pub(crate) composer: TextArea<'static>,
    pub(crate) composer_preview: bool,
    pub(crate) input_history: InputHistory,
    pub(crate) completion_visibility: CompletionVisibility,
    pub(crate) inline_cycle: InlineCycleState,
}

impl ThreadState {
    /// Returns the number of replies (all posts except the root post).
    #[must_use]
    pub(crate) fn reply_count(&self) -> usize {
        self.session.reply_count(&self.stream.buffer)
    }

    /// Returns the root post (always the first entry if present).
    #[must_use]
    pub(crate) fn root_post(&self) -> Option<&Post> {
        self.session.root_post(&self.stream.buffer)
    }
}

impl AppState {
    /// Allocates a new monotonic request ID for thread post loads.
    pub(crate) const fn next_thread_request_id(&mut self) -> u64 {
        self.thread_request_id = self.thread_request_id.wrapping_add(1);
        self.thread_request_id
    }

    /// Returns `true` if the open thread panel is currently displaying the initial loading spinner.
    #[must_use]
    pub(crate) fn is_thread_loading(&self) -> bool {
        self.thread
            .as_deref()
            .is_some_and(|thread| thread.session.loading && thread.reply_count() == 0)
    }

    /// Opens the thread for `root_post` and focuses the dedicated thread reply composer.
    pub(crate) fn open_thread(&mut self, channel_id: Uuid, root_post: Post) -> u64 {
        let request_id = self.next_thread_request_id();
        let root_post_id = root_post.id;
        let placeholder = if self.is_channel_deactivated_dm(channel_id) {
            t!("composer.deactivated_dm_placeholder").into_owned()
        } else {
            t!("thread.reply_placeholder").into_owned()
        };
        let composer = kerm_tui::new_composer_textarea(ComposerStyle::new(
            &self.theme,
            &placeholder,
            self.overlay == Overlay::None,
        ));

        self.thread = Some(Box::new(ThreadState {
            session: ThreadSession::new(channel_id, root_post_id, request_id),
            stream: MessageStreamState::with_posts(vec![root_post]),
            composer,
            composer_preview: false,
            input_history: InputHistory::default(),
            completion_visibility: CompletionVisibility::Visible,
            inline_cycle: InlineCycleState::default(),
        }));
        if self.is_channel_previewed(channel_id) {
            self.focus = FocusPane::ThreadMessages;
        } else {
            self.focus = FocusPane::ThreadComposer;
            self.restore_thread_draft(channel_id, root_post_id);
        }
        self.sync_composer_focus();
        request_id
    }

    /// Closes the open thread panel and restores focus to `Messages` if it was inside the thread.
    pub(crate) fn close_thread(&mut self) {
        self.thread = None;
        self.editing_post.take_if(|e| e.in_thread);
        self.editing_scheduled.take_if(|e| e.root_id.is_some());
        self.pending_broadcast_check
            .take_if(|p| matches!(p.target, super::BroadcastSendTarget::Thread { .. }));
        if matches!(
            self.focus,
            FocusPane::ThreadMessages | FocusPane::ThreadComposer
        ) {
            self.focus = match self.main_view {
                MainView::Threads => FocusPane::ThreadsList,
                MainView::Drafts => FocusPane::DraftsList,
                MainView::Channel => FocusPane::Messages,
            };
        }
        self.sync_composer_focus();
    }

    /// Applies a loaded thread `PostList` if it matches the open thread and request ID.
    pub(crate) fn apply_thread_posts(&mut self, page: LoadedThreadPage) -> bool {
        let Some(thread) = self.thread.as_deref_mut() else {
            return false;
        };
        if !thread.session.matches_request(
            page.channel_id,
            page.root_post_id,
            page.request_id,
            page.is_older_page,
        ) {
            return false;
        }
        if let Some(selected_id) =
            thread
                .session
                .apply_page(&mut thread.stream.buffer, page.posts, page.is_older_page)
        {
            thread.stream.selected_post_id = Some(selected_id);
            thread.stream.pending_scroll_to_selected.set(true);
        }
        thread.stream.bump_revision();
        self.insert_users(page.users);
        self.sync_open_thread_reply_count();
        true
    }

    /// Inserts or updates a post in the open thread (reply or root) and syncs the root reply count.
    pub(crate) fn upsert_thread_reply(&mut self, post: Post) {
        let post_id = post.id;
        let Some(thread) = self.thread.as_deref_mut() else {
            return;
        };
        match thread.session.upsert_post(&mut thread.stream.buffer, post) {
            ThreadUpsertOutcome::Ignored => return,
            ThreadUpsertOutcome::RootDeleted => {
                self.close_thread();
                return;
            }
            ThreadUpsertOutcome::Deleted => {
                if thread.stream.selected_post_id == Some(post_id) {
                    thread.stream.selected_post_id = None;
                }
                thread.stream.bump_revision();
            }
            ThreadUpsertOutcome::Updated => {
                thread.stream.bump_revision();
            }
            ThreadUpsertOutcome::Inserted => {
                thread.stream.scroll_from_bottom.set(0);
                thread.stream.bump_revision();
            }
        }
        self.sync_open_thread_reply_count();
    }

    pub(super) fn sync_open_thread_reply_count(&mut self) {
        let Some(thread) = self.thread.as_deref() else {
            return;
        };
        if thread
            .session
            .sync_root_reply_count(&thread.stream.buffer, &mut self.stream.buffer)
        {
            self.stream.bump_revision();
        }
    }
}
