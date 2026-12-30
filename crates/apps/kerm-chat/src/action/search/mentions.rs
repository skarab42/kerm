//! Recent Mentions tab TEA handlers and shared filtered-tab pagination prefetch.

use kerm_chat_core::search::build_recent_mentions_query;

use super::{SEARCH_PREFETCH_THRESHOLD, build_search_params};
use crate::{
    action::{Effect, QueryEffect},
    state::{AppState, Overlay, SearchModalState, SearchTab},
};

/// Opens the global Search modal on the Recent Mentions tab and loads page 0 of mentions.
pub(in crate::action) fn open_mentions_modal(state: &mut AppState) -> Vec<Effect> {
    let modal = SearchModalState::open_mentions(&state.theme, &state.keymap.common);
    state.open_overlay(Overlay::Search(Box::new(modal)));
    load_mentions_effect(state)
}

/// Loads page 0 of recent mentions for the authenticated user using an OR-search query.
///
/// If no user is loaded or `build_recent_mentions_query` yields an empty string, marks the
/// Mentions tab loaded with an empty list without issuing an invalid empty API search.
pub(super) fn load_mentions_effect(state: &mut AppState) -> Vec<Effect> {
    let terms = state
        .me
        .as_ref()
        .map_or_default(build_recent_mentions_query);
    if terms.is_empty() {
        if let Overlay::Search(modal) = &mut state.overlay {
            modal.mentions.query.clear();
            modal.mentions.posts.clear();
            modal.mentions.matches.clear();
            modal.mentions.pagination.reset();
            modal.mentions.has_limitation = false;
            modal.mentions.loaded = true;
            modal.loading = false;
            modal.selected = 0;
        }
        return Vec::new();
    }
    let request_id = state.next_search_request_id();
    let Some(mut params) = build_search_params(state, request_id, terms.clone(), 0) else {
        return Vec::new();
    };
    params.is_or_search = true;
    if let Overlay::Search(modal) = &mut state.overlay {
        modal.mentions.query = terms;
        modal.mentions.posts.clear();
        modal.mentions.matches.clear();
        modal.mentions.pagination.reset();
        modal.mentions.has_limitation = false;
        modal.mentions.request_id = request_id;
        modal.loading = true;
        modal.selected = 0;
    }
    vec![Effect::Query(QueryEffect::SearchMentions(params))]
}

struct FilteredPrefetch {
    visible_len: usize,
    selected: usize,
    next_page: u32,
    terms: String,
    is_or_search: bool,
}

fn filtered_prefetch_candidate(state: &AppState, tab: SearchTab) -> Option<FilteredPrefetch> {
    let Overlay::Search(modal) = &state.overlay else {
        return None;
    };
    if modal.tab != tab || modal.loading {
        return None;
    }
    match tab {
        SearchTab::Files
            if modal.file_search.pagination.has_more
                && !modal.file_search.pagination.loading_more
                && !modal.file_search.submitted_query.is_empty()
                && !modal.file_search.files.is_empty() =>
        {
            Some(FilteredPrefetch {
                visible_len: modal.visible_files().len(),
                selected: modal.selected,
                next_page: modal.file_search.pagination.page.saturating_add(1),
                terms: modal.file_search.submitted_query.clone(),
                is_or_search: false,
            })
        }
        SearchTab::Mentions
            if modal.mentions.pagination.has_more
                && !modal.mentions.pagination.loading_more
                && !modal.mentions.query.is_empty()
                && !modal.mentions.posts.is_empty() =>
        {
            Some(FilteredPrefetch {
                visible_len: state.filtered_mentions_posts(modal).len(),
                selected: modal.selected,
                next_page: modal.mentions.pagination.page.saturating_add(1),
                terms: modal.mentions.query.clone(),
                is_or_search: true,
            })
        }
        _ => None,
    }
}

/// Prefetches the next page for client-filtered paginated tabs (`Files` or `Mentions`) when
/// navigating near the bottom of visible rows or when filtering leaves sparse rows.
pub(super) fn maybe_prefetch_filtered_page(state: &mut AppState, tab: SearchTab) -> Vec<Effect> {
    let Some(cand) = filtered_prefetch_candidate(state, tab) else {
        return Vec::new();
    };
    let near_bottom = cand.visible_len <= SEARCH_PREFETCH_THRESHOLD
        || cand
            .visible_len
            .saturating_sub(1)
            .saturating_sub(cand.selected)
            <= SEARCH_PREFETCH_THRESHOLD;
    if !near_bottom {
        return Vec::new();
    }
    let request_id = state.next_search_request_id();
    let Some(mut params) = build_search_params(state, request_id, cand.terms, cand.next_page)
    else {
        return Vec::new();
    };
    params.is_or_search = cand.is_or_search;
    if let Overlay::Search(modal) = &mut state.overlay {
        if tab == SearchTab::Files {
            modal.file_search.pagination.loading_more = true;
            modal.file_search.request_id = request_id;
        } else {
            modal.mentions.pagination.loading_more = true;
            modal.mentions.request_id = request_id;
        }
    }
    let effect = if tab == SearchTab::Files {
        QueryEffect::SearchFiles(params)
    } else {
        QueryEffect::SearchMentions(params)
    };
    vec![Effect::Query(effect)]
}
