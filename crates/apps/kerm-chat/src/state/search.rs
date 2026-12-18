//! Search & Saved modal fuzzy filtering and async result application on [`AppState`].

use kerm_chat_api::models::post::{Post, PostList};
use kerm_chat_core::lookup::{self, SavedPostLookupContext, ordered_posts_from_list};
use uuid::Uuid;

use super::{AppState, Overlay, SearchModalState, SearchTab};

impl AppState {
    /// Allocates a new monotonic request ID for search and flagged-post modal queries.
    pub(crate) const fn next_search_request_id(&mut self) -> u64 {
        self.search_request_id = self.search_request_id.wrapping_add(1);
        self.search_request_id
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
            && modal.request_id == request_id
        {
            modal.results = ordered_posts_from_list(posts);
            modal.limitations.search = posts.has_limitation;
            if modal.tab == SearchTab::Search {
                modal.loading = false;
                modal.selected = 0;
            }
        }
    }

    /// Applies a fenced flagged-posts response to `flagged_post_ids` and the active Saved tab.
    pub(crate) fn apply_flagged_loaded(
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
        if request_id != self.search_request_id {
            return;
        }
        self.flagged_post_ids = posts.posts.keys().copied().collect();
        if let Overlay::Search(modal) = &mut self.overlay
            && modal.request_id == request_id
        {
            modal.saved_posts = ordered_posts_from_list(posts);
            modal.saved_loaded = true;
            modal.limitations.saved = posts.has_limitation;
            if modal.tab == SearchTab::Saved {
                modal.loading = false;
                modal.selected = 0;
            }
        }
    }

    /// Clears modal loading state and surfaces an error banner for a fenced search/flagged failure.
    pub(crate) fn apply_search_failed(
        &mut self,
        generation: u64,
        request_id: u64,
        message: String,
    ) {
        if generation != self.workspace_generation {
            return;
        }
        let matched = if let Overlay::Search(modal) = &mut self.overlay
            && modal.request_id == request_id
        {
            modal.loading = false;
            true
        } else {
            false
        };
        if matched {
            self.set_error(message);
        }
    }

    /// Rolls back an optimistic bookmark/flag toggle on API failure and surfaces an error banner.
    ///
    /// Returns `false` and leaves state untouched if the failure belongs to an older workspace
    /// generation or was superseded by a newer toggle for the same post.
    pub(crate) fn apply_set_flagged_failed(
        &mut self,
        (generation, request_id): (u64, u64),
        post_id: Uuid,
        attempted_flagged: bool,
        message: String,
    ) -> bool {
        if generation != self.workspace_generation
            || self.bookmark_request_ids.get(&post_id) != Some(&request_id)
        {
            return false;
        }
        if attempted_flagged {
            self.flagged_post_ids.remove(&post_id);
        } else {
            self.flagged_post_ids.insert(post_id);
            if let Overlay::Search(modal) = &mut self.overlay {
                modal.saved_loaded = false;
            }
        }
        self.set_error(message);
        true
    }
}
