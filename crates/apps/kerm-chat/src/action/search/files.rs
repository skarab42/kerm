//! File Search tab TEA handlers: submission, pagination, type filters, and result actions.

use kerm_chat_api::models::post::FileInfo;
use kerm_chat_core::search::FileTypeFilter;
use rust_i18n::t;

use super::{SEARCH_PREFETCH_THRESHOLD, build_search_params, prepare_search_submit};
use crate::{
    action::{
        Effect, QueryEffect,
        media::{emit_download_attachment, preview_file_info},
    },
    state::{AppState, Overlay, SearchTab},
};

/// Submits page 0 of a file search for the current modal input query.
pub(super) fn submit_file_search_query(state: &mut AppState) -> Vec<Effect> {
    let Some(params) = prepare_search_submit(state, |modal, terms, request_id| {
        modal.file_search.submitted_query = terms;
        modal.file_search.files.clear();
        modal.file_search.pagination.reset();
        modal.file_search.has_limitation = false;
        modal.file_search.request_id = request_id;
    }) else {
        return Vec::new();
    };
    vec![Effect::Query(QueryEffect::SearchFiles(params))]
}

/// Prefetches the next page of file results when navigating near the bottom of visible files
/// (or when a filter leaves `<= SEARCH_PREFETCH_THRESHOLD` visible items).
pub(super) fn maybe_prefetch_next_files_page(state: &mut AppState) -> Vec<Effect> {
    let should_prefetch = match &state.overlay {
        Overlay::Search(modal)
            if modal.tab == SearchTab::Files
                && modal.file_search.pagination.has_more
                && !modal.loading
                && !modal.file_search.pagination.loading_more
                && !modal.file_search.submitted_query.is_empty()
                && !modal.file_search.files.is_empty() =>
        {
            let visible_len = modal.visible_files().len();
            visible_len <= SEARCH_PREFETCH_THRESHOLD
                || visible_len.saturating_sub(1).saturating_sub(modal.selected)
                    <= SEARCH_PREFETCH_THRESHOLD
        }
        _ => false,
    };
    if !should_prefetch {
        return Vec::new();
    }
    let request_id = state.next_search_request_id();
    let (next_page, terms) = match &state.overlay {
        Overlay::Search(modal) => (
            modal.file_search.pagination.page.saturating_add(1),
            modal.file_search.submitted_query.clone(),
        ),
        _ => return Vec::new(),
    };
    let Some(params) = build_search_params(state, request_id, terms, next_page) else {
        return Vec::new();
    };
    if let Overlay::Search(modal) = &mut state.overlay {
        modal.file_search.pagination.loading_more = true;
        modal.file_search.request_id = request_id;
    }
    vec![Effect::Query(QueryEffect::SearchFiles(params))]
}

/// Sets the active [`FileTypeFilter`] on the Files tab, resetting selection and prefetching if sparse.
pub(in crate::action) fn set_file_type_filter(
    state: &mut AppState,
    filter: FileTypeFilter,
) -> Vec<Effect> {
    let Overlay::Search(modal) = &mut state.overlay else {
        return Vec::new();
    };
    if modal.tab != SearchTab::Files || modal.file_search.filter == filter {
        return Vec::new();
    }
    modal.file_search.filter = filter;
    modal.selected = 0;
    maybe_prefetch_next_files_page(state)
}

/// Cycles the active [`FileTypeFilter`] forward (`next == true`) or backward (`next == false`).
pub(super) fn cycle_file_type_filter(state: &mut AppState, next: bool) -> Vec<Effect> {
    let target = match &state.overlay {
        Overlay::Search(modal) if modal.tab == SearchTab::Files => {
            if next {
                modal.file_search.filter.next()
            } else {
                modal.file_search.filter.prev()
            }
        }
        _ => return Vec::new(),
    };
    set_file_type_filter(state, target)
}

fn selected_search_file(state: &AppState) -> Option<FileInfo> {
    let Overlay::Search(modal) = &state.overlay else {
        return None;
    };
    if modal.loading || modal.tab != SearchTab::Files {
        return None;
    }
    let visible = modal.visible_files();
    visible
        .get(modal.selected.min(visible.len().saturating_sub(1)))
        .copied()
        .cloned()
}

/// Opens the in-TUI media preview modal (`Enter` / click) for the highlighted file search result.
pub(in crate::action) fn preview_selected_search_file(state: &mut AppState) -> Vec<Effect> {
    selected_search_file(state).map_or_else(Vec::new, |file| preview_file_info(state, file))
}

/// Downloads and opens the highlighted file search result in the OS default app (`Ctrl+O`).
pub(super) fn open_selected_search_file(state: &mut AppState) -> Vec<Effect> {
    selected_search_file(state).map_or_else(Vec::new, |file| {
        emit_download_attachment(state, file.id, file.name, true)
    })
}

/// Closes the search modal and jumps to the parent post of the highlighted file (`Ctrl+G`).
pub(super) fn jump_to_selected_search_file_post(state: &mut AppState) -> Vec<Effect> {
    let Some(file) = selected_search_file(state) else {
        return Vec::new();
    };
    let Some(post_id) = file.post_id else {
        state.set_info(t!("search.file_no_post").into_owned());
        return Vec::new();
    };
    let Some(subdomain) = state.active_server().map(|s| s.name.clone()) else {
        return Vec::new();
    };
    state.take_overlay();
    vec![Effect::Query(QueryEffect::LoadPostForJump {
        generation: state.workspace_generation,
        subdomain,
        post_id,
    })]
}
