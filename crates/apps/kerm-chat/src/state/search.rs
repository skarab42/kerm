//! Search & Saved modal fuzzy filtering and async result application on [`AppState`].

use std::collections::HashSet;

use kerm_chat_api::{
    FileSearchResults, PostSearchResults,
    models::post::{Post, PostList},
};
use kerm_chat_core::{
    loader::SEARCH_PAGE_SIZE,
    lookup::{self, SavedPostLookupContext, ordered_posts_from_list},
};
use uuid::Uuid;

use super::{AppState, Overlay, SearchModalState, SearchTab, overlays::clamp_list_index};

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
            Overlay::Search(s)
                if s.loading
                    || s.pagination.loading_more
                    || s.file_search.pagination.loading_more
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

    /// Applies a fenced paginated search-posts response to the active Search modal.
    pub(crate) fn apply_search_loaded(
        &mut self,
        (generation, request_id): (u64, u64),
        page: u32,
        mut results: PostSearchResults,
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
            let raw_order_len = results.order.len();
            let has_next_flag = results.has_next || results.next_post_id.is_some();
            let mut page_matches = std::mem::take(&mut results.matches);
            let post_list = results.into_post_list();
            let incoming = ordered_posts_from_list(&post_list);

            let mut existing: HashSet<Uuid> = if page == 0 {
                modal.results.clear();
                modal.matches.clear();
                modal.selected = 0;
                modal.limitations.search = post_list.has_limitation;
                HashSet::with_capacity(incoming.len())
            } else {
                modal.limitations.search |= post_list.has_limitation;
                modal.results.iter().map(|p| p.id).collect()
            };
            let mut appended = 0;
            for post in incoming {
                if existing.insert(post.id) {
                    if let Some(terms) = page_matches.remove(&post.id) {
                        modal.matches.insert(post.id, terms);
                    }
                    modal.results.push(post);
                    appended += 1;
                }
            }

            modal.pagination.page = page;
            modal.pagination.has_more =
                appended > 0 && (has_next_flag || raw_order_len >= usize::from(SEARCH_PAGE_SIZE));
            modal.loading = false;
            modal.pagination.loading_more = false;
        }
    }

    /// Applies a fenced paginated file-search response to the active Search modal's Files tab.
    pub(crate) fn apply_files_loaded(
        &mut self,
        (generation, request_id): (u64, u64),
        page: u32,
        mut results: FileSearchResults,
        users: Vec<kerm_chat_api::models::user::User>,
    ) {
        if generation != self.workspace_generation {
            return;
        }
        self.insert_users(users);
        if let Overlay::Search(modal) = &mut self.overlay
            && modal.tab == SearchTab::Files
            && modal.file_search.request_id == request_id
        {
            let raw_order_len = results.order.len();
            let has_next_cursor = results.next_file_info_id.is_some();

            let mut existing: HashSet<String> = if page == 0 {
                modal.file_search.files.clear();
                modal.selected = 0;
                modal.file_search.has_limitation = results.has_limitation;
                HashSet::with_capacity(raw_order_len)
            } else {
                modal.file_search.has_limitation |= results.has_limitation;
                modal
                    .file_search
                    .files
                    .iter()
                    .map(|f| f.id.clone())
                    .collect()
            };

            let mut appended = 0;
            for file_id in results.order {
                if let Some(file) = results.file_infos.remove(&file_id)
                    && existing.insert(file.id.clone())
                {
                    modal.file_search.files.push(file);
                    appended += 1;
                }
            }

            modal.file_search.pagination.page = page;
            modal.file_search.pagination.has_more =
                appended > 0 && (has_next_cursor || raw_order_len >= usize::from(SEARCH_PAGE_SIZE));
            modal.loading = false;
            modal.file_search.pagination.loading_more = false;
            let visible_len = modal.visible_files().len();
            clamp_list_index(&mut modal.selected, visible_len);
        }
    }

    /// Clears Files-tab loading state and surfaces an error banner for a fenced file-search failure.
    pub(crate) fn apply_files_failed(&mut self, generation: u64, request_id: u64, message: String) {
        if generation != self.workspace_generation {
            return;
        }
        let matched = if let Overlay::Search(modal) = &mut self.overlay
            && modal.tab == SearchTab::Files
            && modal.file_search.request_id == request_id
        {
            if modal.file_search.pagination.loading_more {
                modal.file_search.pagination.loading_more = false;
                modal.file_search.pagination.has_more = false;
            }
            modal.loading = false;
            true
        } else {
            false
        };
        if matched {
            self.set_error(message);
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
            if modal.pagination.loading_more {
                modal.pagination.loading_more = false;
                modal.pagination.has_more = false;
            }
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
