//! Search, Files, Mentions & Saved modal queries and local fuzzy filtering on [`AppState`].

mod apply;

use kerm_chat_api::models::post::Post;
use kerm_chat_core::lookup::{self, SavedPostLookupContext};
use uuid::Uuid;

use super::{AppState, Overlay, SearchModalState, SearchTab};

impl AppState {
    /// Allocates a new monotonic request ID for search modal queries.
    pub(crate) const fn next_search_request_id(&mut self) -> u64 {
        self.search_request_id = self.search_request_id.wrapping_add(1);
        self.search_request_id
    }

    /// Allocates a new monotonic request ID for flagged-post loads, fencing earlier
    /// `LoadFlaggedPosts` snapshots against newer loads and optimistic bookmark toggles.
    pub(crate) const fn next_flagged_request_id(&mut self) -> u64 {
        self.flagged_request_id = self.flagged_request_id.wrapping_add(1);
        self.flagged_request_id
    }

    /// Returns `true` when the Search modal needs periodic ticks (spinner or search debounce).
    #[must_use]
    pub(crate) fn is_search_loading(&self) -> bool {
        matches!(
            &self.overlay,
            Overlay::Search(s)
                if s.loading
                    || s.pagination.loading_more
                    || s.file_search.pagination.loading_more
                    || s.mentions.pagination.loading_more
                    || (matches!(s.tab, SearchTab::Search | SearchTab::Files)
                        && s.debounce_ticks > 0)
        )
    }

    /// Returns the number of visible rows in the active tab of `modal`.
    #[must_use]
    pub(crate) fn search_modal_visible_len(&self, modal: &SearchModalState) -> usize {
        match modal.tab {
            SearchTab::Search => modal.results.len(),
            SearchTab::Files => modal.visible_files().len(),
            SearchTab::Mentions => self.filtered_mentions_posts(modal).len(),
            SearchTab::Saved => self.filtered_saved_posts(modal).len(),
        }
    }

    /// Returns the posts currently visible in the active tab of `modal`.
    #[must_use]
    pub(crate) fn search_modal_visible_posts<'a>(
        &self,
        modal: &'a SearchModalState,
    ) -> Vec<&'a Post> {
        match modal.tab {
            SearchTab::Search => modal.results.iter().collect(),
            SearchTab::Files => Vec::new(),
            SearchTab::Mentions => self.filtered_mentions_posts(modal),
            SearchTab::Saved => self.filtered_saved_posts(modal),
        }
    }

    /// Filters `modal.saved_posts` client-side via `kerm_chat_core::lookup` across message text,
    /// attachment summary, channel label/slug, and resolved author name.
    #[must_use]
    pub(crate) fn filtered_saved_posts<'a>(&self, modal: &'a SearchModalState) -> Vec<&'a Post> {
        self.filter_posts_locally(&modal.saved_posts, modal.query())
    }

    /// Filters `modal.mentions.posts` client-side via `kerm_chat_core::lookup` across message text,
    /// attachment summary, channel label/slug, and resolved author name.
    #[must_use]
    pub(crate) fn filtered_mentions_posts<'a>(&self, modal: &'a SearchModalState) -> Vec<&'a Post> {
        self.filter_posts_locally(&modal.mentions.posts, modal.query())
    }

    fn filter_posts_locally<'a>(&self, posts: &'a [Post], query: &str) -> Vec<&'a Post> {
        let ctx = SavedPostLookupContext {
            channel_entries: &self.channel_entries,
            channels: &self.channels,
            me: self.me.as_ref(),
            users: &self.users,
        };
        lookup::filtered_saved_posts(posts, query, &ctx)
    }

    /// Resolves a display target (`#channel`, `🔒 private`, `@dm`) for `channel_id`.
    #[must_use]
    pub(crate) fn channel_display_target(&self, channel_id: Uuid) -> String {
        if let Some(ch) = self.preview_channel.as_ref().filter(|c| c.id == channel_id) {
            return format!(
                "#{}",
                kerm_chat_core::channel_lifecycle::channel_display_name(ch)
            );
        }
        lookup::channel_display_target(&self.channel_entries, &self.channels, channel_id)
    }

    /// Rolls back an optimistic bookmark/flag toggle on API failure and surfaces an error banner.
    ///
    /// Returns `Some(previous_flagged)` if the failure matched the active fence and was rolled
    /// back, or `None` if it belonged to an older workspace generation or was superseded by a
    /// newer toggle for the same post.
    pub(crate) fn apply_set_flagged_failed(
        &mut self,
        (generation, request_id): (u64, u64),
        post_id: Uuid,
        message: String,
    ) -> Option<bool> {
        if generation != self.workspace_generation {
            return None;
        }
        let previous_flagged = self.bookmark_requests.take_rollback(&post_id, request_id)?;
        if previous_flagged {
            self.flagged_post_ids.insert(post_id);
            if let Overlay::Search(modal) = &mut self.overlay {
                modal.saved_loaded = false;
            }
        } else {
            self.flagged_post_ids.remove(&post_id);
        }
        self.set_error(message);
        Some(previous_flagged)
    }
}
