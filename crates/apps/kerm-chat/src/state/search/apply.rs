//! Async search, mentions, file-search, and flagged-post result reducers on [`super::AppState`].

use std::collections::BTreeMap;

use kerm_chat_api::{
    FileSearchResults, PostSearchResults,
    models::{
        post::{Post, PostList},
        user::User,
    },
};
use kerm_chat_core::{
    lookup::ordered_posts_from_list,
    search::{merge_file_search_page, merge_post_search_page},
};
use uuid::Uuid;

use crate::state::{
    AppState, Overlay, SearchTab, overlays::clamp_list_index, search_modal::SearchPagination,
};

struct PostPageTarget<'a> {
    posts: &'a mut Vec<Post>,
    matches: &'a mut BTreeMap<Uuid, Vec<String>>,
    pagination: &'a mut SearchPagination,
    has_limitation: &'a mut bool,
    selected: &'a mut usize,
}

fn apply_post_search_page(target: &mut PostPageTarget<'_>, page: u32, results: PostSearchResults) {
    if page == 0 {
        *target.selected = 0;
    }
    let outcome = merge_post_search_page(
        target.posts,
        target.matches,
        target.has_limitation,
        page,
        results,
    );
    target.pagination.page = page;
    target.pagination.has_more = outcome.has_more;
    target.pagination.loading_more = false;
}

impl AppState {
    /// Applies a fenced paginated search-posts response to the active Search modal.
    pub(crate) fn apply_search_loaded(
        &mut self,
        (generation, request_id): (u64, u64),
        page: u32,
        results: PostSearchResults,
        users: Vec<User>,
    ) {
        if generation != self.workspace_generation {
            return;
        }
        self.insert_users(users);
        if let Overlay::Search(modal) = &mut self.overlay
            && modal.tab == SearchTab::Search
            && modal.request_id == request_id
        {
            apply_post_search_page(
                &mut PostPageTarget {
                    posts: &mut modal.results,
                    matches: &mut modal.matches,
                    pagination: &mut modal.pagination,
                    has_limitation: &mut modal.limitations.search,
                    selected: &mut modal.selected,
                },
                page,
                results,
            );
            modal.loading = false;
        }
    }

    /// Applies a fenced paginated recent-mentions response to the active Search modal.
    pub(crate) fn apply_mentions_loaded(
        &mut self,
        (generation, request_id): (u64, u64),
        page: u32,
        results: PostSearchResults,
        users: Vec<User>,
    ) {
        if generation != self.workspace_generation {
            return;
        }
        self.insert_users(users);
        let matched = if let Overlay::Search(modal) = &mut self.overlay
            && modal.tab == SearchTab::Mentions
            && modal.mentions.request_id == request_id
        {
            apply_post_search_page(
                &mut PostPageTarget {
                    posts: &mut modal.mentions.posts,
                    matches: &mut modal.mentions.matches,
                    pagination: &mut modal.mentions.pagination,
                    has_limitation: &mut modal.mentions.has_limitation,
                    selected: &mut modal.selected,
                },
                page,
                results,
            );
            modal.mentions.loaded = true;
            modal.loading = false;
            true
        } else {
            false
        };
        if matched {
            let visible_len = match &self.overlay {
                Overlay::Search(modal) => self.filtered_mentions_posts(modal).len(),
                _ => 0,
            };
            if let Overlay::Search(modal) = &mut self.overlay {
                clamp_list_index(&mut modal.selected, visible_len);
            }
        }
    }

    /// Applies a fenced paginated file-search response to the active Search modal's Files tab.
    pub(crate) fn apply_files_loaded(
        &mut self,
        (generation, request_id): (u64, u64),
        page: u32,
        results: FileSearchResults,
        users: Vec<User>,
    ) {
        if generation != self.workspace_generation {
            return;
        }
        self.insert_users(users);
        if let Overlay::Search(modal) = &mut self.overlay
            && modal.tab == SearchTab::Files
            && modal.file_search.request_id == request_id
        {
            if page == 0 {
                modal.selected = 0;
            }
            let outcome = merge_file_search_page(
                &mut modal.file_search.files,
                &mut modal.file_search.has_limitation,
                page,
                results,
            );
            modal.file_search.pagination.page = page;
            modal.file_search.pagination.has_more = outcome.has_more;
            modal.loading = false;
            modal.file_search.pagination.loading_more = false;
            let visible_len = modal.visible_files().len();
            clamp_list_index(&mut modal.selected, visible_len);
        }
    }

    /// Applies a fenced flagged-posts response to `flagged_post_ids` and the active Saved tab.
    pub(crate) fn apply_flagged_loaded(
        &mut self,
        (generation, request_id): (u64, u64),
        posts: &PostList,
        users: Vec<User>,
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
                clamp_list_index(&mut modal.selected, len);
            }
        }
    }

    /// Clears modal loading state and surfaces an error banner for a fenced tab query failure
    /// (suppressing banners for background realtime refreshes).
    pub(crate) fn apply_tab_query_failed(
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
        {
            let (req_id, pagination) = match tab {
                SearchTab::Search => (modal.request_id, Some(&mut modal.pagination)),
                SearchTab::Files => (
                    modal.file_search.request_id,
                    Some(&mut modal.file_search.pagination),
                ),
                SearchTab::Mentions => (
                    modal.mentions.request_id,
                    Some(&mut modal.mentions.pagination),
                ),
                SearchTab::Saved => (modal.request_id, None),
            };
            if req_id == request_id {
                if let Some(pg) = pagination
                    && pg.loading_more
                {
                    pg.loading_more = false;
                    pg.has_more = false;
                }
                modal.loading = false;
                true
            } else {
                false
            }
        } else {
            false
        };
        if matched && !background {
            self.set_error(message);
        }
    }
}
