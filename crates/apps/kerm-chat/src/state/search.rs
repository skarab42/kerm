//! Search & Saved modal fuzzy filtering and async result application on [`AppState`].

use kerm_chat_api::models::post::{Post, PostList};
use kerm_chat_core::lookup::{self, SavedPostLookupContext, ordered_posts_from_list};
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

    /// Returns `true` when the Search/Saved modal needs periodic ticks (spinner or search debounce).
    #[must_use]
    pub(crate) fn is_search_loading(&self) -> bool {
        matches!(
            &self.overlay,
            Overlay::Search(s) if s.loading || (s.tab == SearchTab::Search && s.debounce_ticks > 0)
        )
    }

    /// Returns the posts currently visible in the active tab of `modal`.
    #[must_use]
    pub(crate) fn search_modal_visible_posts<'a>(
        &self,
        modal: &'a SearchModalState,
    ) -> Vec<&'a Post> {
        match modal.tab {
            SearchTab::Search => modal.results.iter().collect(),
            SearchTab::Saved => self.filtered_saved_posts(modal),
        }
    }

    /// Filters `modal.saved_posts` client-side via `kerm_chat_core::lookup` across message text,
    /// attachment summary, channel label/slug, and resolved author name.
    #[must_use]
    pub(crate) fn filtered_saved_posts<'a>(&self, modal: &'a SearchModalState) -> Vec<&'a Post> {
        let ctx = SavedPostLookupContext {
            channel_entries: &self.channel_entries,
            channels: &self.channels,
            me: self.me.as_ref(),
            users: &self.users,
        };
        lookup::filtered_saved_posts(&modal.saved_posts, modal.query(), &ctx)
    }

    /// Resolves a display target (`#channel`, `🔒 private`, `@dm`) for `channel_id`.
    #[must_use]
    pub(crate) fn channel_display_target(&self, channel_id: Uuid) -> String {
        lookup::channel_display_target(&self.channel_entries, &self.channels, channel_id)
    }

    /// Applies a fenced search-posts response to the active Search modal.
    pub(crate) fn apply_search_loaded(
        &mut self,
        generation: u64,
        request_id: u64,
        posts: &PostList,
        users: Vec<kerm_chat_api::models::user::User>,
    ) {
        if generation != self.workspace_generation {
            return;
        }
        self.insert_users(users);
        if let Overlay::Search(modal) = &mut self.overlay
            && modal.tab == SearchTab::Search
            && modal.request_id == request_id
        {
            modal.results = ordered_posts_from_list(posts);
            modal.limitations.search = posts.has_limitation;
            modal.loading = false;
            modal.selected = 0;
        }
    }

    /// Applies a fenced flagged-posts response to `flagged_post_ids` and the active Saved tab.
    pub(crate) fn apply_flagged_loaded(
        &mut self,
        (generation, request_id): (u64, u64),
        posts: &PostList,
        users: Vec<kerm_chat_api::models::user::User>,
        background: bool,
    ) {
        if generation != self.workspace_generation {
            return;
        }
        self.insert_users(users);
        if request_id != self.flagged_request_id {
            return;
        }
        self.flagged_post_ids = posts.posts.keys().copied().collect();
        let clamp_saved_selection = if let Overlay::Search(modal) = &mut self.overlay {
            let was_loaded = modal.saved_loaded;
            modal.saved_posts = ordered_posts_from_list(posts);
            modal.saved_loaded = true;
            modal.limitations.saved = posts.has_limitation;
            if modal.tab == SearchTab::Saved {
                modal.loading = false;
                if !background || !was_loaded {
                    modal.selected = 0;
                    false
                } else {
                    true
                }
            } else {
                false
            }
        } else {
            false
        };
        if clamp_saved_selection {
            let len = match &self.overlay {
                Overlay::Search(modal) => self.search_modal_visible_posts(modal).len(),
                _ => 0,
            };
            if let Overlay::Search(modal) = &mut self.overlay {
                modal.selected = modal.selected.min(len.saturating_sub(1));
            }
        }
    }

    /// Clears modal loading state and surfaces an error banner for a fenced search failure.
    pub(crate) fn apply_search_failed(
        &mut self,
        generation: u64,
        request_id: u64,
        message: String,
    ) {
        self.apply_tab_query_failed((generation, request_id), SearchTab::Search, message, false);
    }

    /// Clears Saved-tab loading state on a fenced flagged-posts failure, suppressing banners for
    /// background realtime refreshes.
    pub(crate) fn apply_flagged_failed(
        &mut self,
        generation: u64,
        request_id: u64,
        message: String,
        background: bool,
    ) {
        self.apply_tab_query_failed(
            (generation, request_id),
            SearchTab::Saved,
            message,
            background,
        );
    }

    fn apply_tab_query_failed(
        &mut self,
        (generation, request_id): (u64, u64),
        tab: SearchTab,
        message: String,
        background: bool,
    ) {
        if generation != self.workspace_generation {
            return;
        }
        let matched = if let Overlay::Search(modal) = &mut self.overlay
            && modal.tab == tab
            && modal.request_id == request_id
        {
            modal.loading = false;
            true
        } else {
            false
        };
        if matched && !background {
            self.set_error(message);
        }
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
