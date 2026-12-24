//! Async search, mentions, file-search, and flagged-post result reducers on [`super::AppState`].

use std::collections::{BTreeMap, HashSet};

use kerm_chat_api::{
    FileSearchResults, PostSearchResults,
    models::{
        post::{Post, PostList},
        user::User,
    },
};
use kerm_chat_core::{loader::SEARCH_PAGE_SIZE, lookup::ordered_posts_from_list};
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

fn apply_post_search_page(
    target: &mut PostPageTarget<'_>,
    page: u32,
    mut results: PostSearchResults,
) {
    let raw_order_len = results.order.len();
    let has_next_flag = results.has_next || results.next_post_id.is_some();
    let mut page_matches = std::mem::take(&mut results.matches);
    let post_list = results.into_post_list();
    let incoming = ordered_posts_from_list(&post_list);

    let mut existing: HashSet<Uuid> = if page == 0 {
        target.posts.clear();
        target.matches.clear();
        *target.selected = 0;
        *target.has_limitation = post_list.has_limitation;
        HashSet::with_capacity(incoming.len())
    } else {
        *target.has_limitation |= post_list.has_limitation;
        target.posts.iter().map(|p| p.id).collect()
    };
    let mut appended = 0;
    for post in incoming {
        if existing.insert(post.id) {
            if let Some(terms) = page_matches.remove(&post.id) {
                target.matches.insert(post.id, terms);
            }
            target.posts.push(post);
            appended += 1;
        }
    }

    target.pagination.page = page;
    target.pagination.has_more =
        appended > 0 && (has_next_flag || raw_order_len >= usize::from(SEARCH_PAGE_SIZE));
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
        mut results: FileSearchResults,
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
