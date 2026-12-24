//! TEA handlers for global workspace search, paginated loading, saved/flagged posts, and bookmarks.

mod files;
mod input;
mod saved;

use kerm_tui::{local_utc_offset_seconds, wrap_index};
use rust_i18n::t;

use self::{
    files::{
        cycle_file_type_filter, jump_to_selected_search_file_post, maybe_prefetch_next_files_page,
        open_selected_search_file, submit_file_search_query,
    },
    saved::{load_saved_posts_effect, unsave_selected_post},
};
pub(super) use self::{
    files::{preview_selected_search_file, set_file_type_filter},
    input::{handle_search_modal_key, is_blocked_single_line_newline, paste_search_input},
    saved::{
        open_saved_modal, refresh_flagged_posts_background, switch_search_tab_to,
        toggle_bookmark_selected_post,
    },
};
use super::{Effect, QueryEffect, SearchAction, jump::jump_to_post, params::SearchPostsParams};
use crate::state::{AppState, Overlay, SearchModalState, SearchTab};

/// Remaining rows from the bottom of search results that trigger automatic next-page prefetch.
pub(super) const SEARCH_PREFETCH_THRESHOLD: usize = 3;

/// Opens the global Search & Saved modal on the Search tab, submitting `initial` if non-empty.
pub(super) fn open_search_modal(state: &mut AppState, initial: Option<String>) -> Vec<Effect> {
    let query = initial.unwrap_or_default();
    let submit = !query.trim().is_empty();
    let modal = SearchModalState::open_search(&query, &state.theme);
    state.open_overlay(Overlay::Search(Box::new(modal)));
    if submit {
        submit_search_query(state)
    } else {
        Vec::new()
    }
}

fn edit_search_input(
    state: &mut AppState,
    mutate: impl FnOnce(&mut SearchModalState, &kerm_tui::Theme),
) -> Vec<Effect> {
    let theme = state.theme;
    let Overlay::Search(modal) = &mut state.overlay else {
        return Vec::new();
    };
    let before = modal.query().to_owned();
    mutate(modal, &theme);
    if modal.query() != before {
        modal.selected = 0;
        modal.reset_operator_completion();
        let tab = modal.tab;
        if matches!(tab, SearchTab::Search | SearchTab::Files) {
            let next_id = state.next_search_request_id();
            if let Overlay::Search(modal) = &mut state.overlay {
                if tab == SearchTab::Search {
                    modal.reset_search_results(next_id);
                } else {
                    modal.reset_file_results(next_id);
                }
            }
        }
    }
    Vec::new()
}

/// Advances the live search debounce timer on each UI tick, submitting when it reaches zero.
pub(super) fn tick_search_debounce(state: &mut AppState) -> Vec<Effect> {
    let tab = if let Overlay::Search(m) = &mut state.overlay
        && matches!(m.tab, SearchTab::Search | SearchTab::Files)
        && m.debounce_ticks > 0
    {
        m.debounce_ticks -= 1;
        (m.debounce_ticks == 0).then_some(m.tab)
    } else {
        None
    };
    match tab {
        Some(SearchTab::Search) => submit_search_query(state),
        Some(SearchTab::Files) => submit_file_search_query(state),
        _ => Vec::new(),
    }
}

/// Moves the selected index across visible search/files/saved results with wrap-around,
/// prefetching the next results page when navigating near the bottom of the list.
pub(super) fn move_search_selection(state: &mut AppState, delta: isize) -> Vec<Effect> {
    let (tab, len) = match &state.overlay {
        Overlay::Search(modal) => (modal.tab, state.search_modal_visible_len(modal)),
        _ => return Vec::new(),
    };
    if let Overlay::Search(modal) = &mut state.overlay
        && let Some(idx) = wrap_index(modal.selected, delta, len)
    {
        modal.selected = idx;
    }
    match tab {
        SearchTab::Search => maybe_prefetch_next_search_page(state),
        SearchTab::Files => maybe_prefetch_next_files_page(state),
        SearchTab::Saved => Vec::new(),
    }
}

fn maybe_prefetch_next_search_page(state: &mut AppState) -> Vec<Effect> {
    let should_prefetch = matches!(
        &state.overlay,
        Overlay::Search(modal)
            if modal.tab == SearchTab::Search
                && modal.pagination.has_more
                && !modal.loading
                && !modal.pagination.loading_more
                && !modal.submitted_query.is_empty()
                && !modal.results.is_empty()
                && modal
                    .results
                    .len()
                    .saturating_sub(1)
                    .saturating_sub(modal.selected)
                    <= SEARCH_PREFETCH_THRESHOLD
    );
    if !should_prefetch {
        return Vec::new();
    }
    let request_id = state.next_search_request_id();
    let (next_page, terms) = match &state.overlay {
        Overlay::Search(modal) => (
            modal.pagination.page.saturating_add(1),
            modal.submitted_query.clone(),
        ),
        _ => return Vec::new(),
    };
    let Some(params) = build_search_params(state, request_id, terms, next_page) else {
        return Vec::new();
    };
    if let Overlay::Search(modal) = &mut state.overlay {
        modal.pagination.loading_more = true;
        modal.request_id = request_id;
    }
    vec![Effect::Query(QueryEffect::SearchPosts(params))]
}

fn confirm_search_modal(state: &mut AppState) -> Vec<Effect> {
    enum ConfirmAction {
        SubmitPosts,
        SubmitFiles,
        JumpPost,
        PreviewFile,
    }
    let action = match &state.overlay {
        Overlay::Search(modal) if modal.loading => return Vec::new(),
        Overlay::Search(modal) if modal.tab == SearchTab::Search => {
            let trimmed = modal.query().trim();
            if !trimmed.is_empty() && (trimmed != modal.submitted_query || modal.results.is_empty())
            {
                ConfirmAction::SubmitPosts
            } else {
                ConfirmAction::JumpPost
            }
        }
        Overlay::Search(modal) if modal.tab == SearchTab::Files => {
            let trimmed = modal.query().trim();
            if !trimmed.is_empty()
                && (trimmed != modal.file_search.submitted_query
                    || modal.file_search.files.is_empty())
            {
                ConfirmAction::SubmitFiles
            } else {
                ConfirmAction::PreviewFile
            }
        }
        Overlay::Search(_) => ConfirmAction::JumpPost,
        _ => return Vec::new(),
    };
    match action {
        ConfirmAction::SubmitPosts => submit_search_query(state),
        ConfirmAction::SubmitFiles => submit_file_search_query(state),
        ConfirmAction::JumpPost => jump_to_selected_search_post(state),
        ConfirmAction::PreviewFile => preview_selected_search_file(state),
    }
}

/// Closes the Search/Saved modal and jumps to the currently highlighted post.
pub(super) fn jump_to_selected_search_post(state: &mut AppState) -> Vec<Effect> {
    let Overlay::Search(modal) = &state.overlay else {
        return Vec::new();
    };
    let visible = state.search_modal_visible_posts(modal);
    let Some((channel_id, post_id, root_id)) = visible
        .get(modal.selected.min(visible.len().saturating_sub(1)))
        .map(|p| (p.channel_id, p.id, p.root_id))
    else {
        return Vec::new();
    };
    state.take_overlay();
    if !state.channels.iter().any(|ch| ch.id == channel_id) {
        state.set_error(t!("messages.jump_channel_unavailable").into_owned());
        return Vec::new();
    }
    jump_to_post(state, channel_id, post_id, root_id)
}

fn active_team(state: &AppState) -> Option<(kerm_chat_api::Subdomain, uuid::Uuid)> {
    state
        .active_server()
        .map(|s| (s.name.clone(), s.effective_team_id()))
}

pub(super) fn build_search_params(
    state: &AppState,
    request_id: u64,
    terms: String,
    page: u32,
) -> Option<SearchPostsParams> {
    let (subdomain, team_id) = active_team(state)?;
    Some(SearchPostsParams {
        generation: state.workspace_generation,
        request_id,
        subdomain,
        team_id,
        terms,
        page,
        time_zone_offset: Some(local_utc_offset_seconds()),
    })
}

pub(super) fn prepare_search_submit(
    state: &mut AppState,
    reset_tab: impl FnOnce(&mut SearchModalState, String, u64),
) -> Option<SearchPostsParams> {
    let request_id = state.next_search_request_id();
    let terms = match &state.overlay {
        Overlay::Search(modal) => modal.query().trim().to_owned(),
        _ => return None,
    };
    if terms.is_empty() {
        return None;
    }
    let params = build_search_params(state, request_id, terms.clone(), 0)?;
    let Overlay::Search(modal) = &mut state.overlay else {
        return None;
    };
    reset_tab(modal, terms, request_id);
    modal.debounce_ticks = 0;
    modal.loading = true;
    modal.selected = 0;
    Some(params)
}

fn submit_search_query(state: &mut AppState) -> Vec<Effect> {
    let Some(params) = prepare_search_submit(state, |modal, terms, request_id| {
        modal.submitted_query = terms;
        modal.results.clear();
        modal.matches.clear();
        modal.pagination.reset();
        modal.limitations.search = false;
        modal.request_id = request_id;
    }) else {
        return Vec::new();
    };
    vec![Effect::Query(QueryEffect::SearchPosts(params))]
}

/// Applies async search, file-search, flagged-post load, and bookmark-toggle failure actions.
pub(super) fn reduce_search(state: &mut AppState, action: SearchAction) -> Vec<Effect> {
    match action {
        SearchAction::SearchLoaded {
            generation,
            request_id,
            page,
            results,
            users,
        } => state.apply_search_loaded((generation, request_id), page, *results, users),
        SearchAction::FilesLoaded {
            generation,
            request_id,
            page,
            results,
            users,
        } => state.apply_files_loaded((generation, request_id), page, *results, users),
        SearchAction::FlaggedLoaded {
            generation,
            request_id,
            posts,
            users,
            background,
        } => state.apply_flagged_loaded((generation, request_id), &posts, users, background),
        other => return reduce_search_outcome(state, other),
    }
    Vec::new()
}

fn reduce_search_outcome(state: &mut AppState, action: SearchAction) -> Vec<Effect> {
    match action {
        SearchAction::SearchFailed {
            generation,
            request_id,
            message,
        } => state.apply_search_failed(generation, request_id, message),
        SearchAction::FilesFailed {
            generation,
            request_id,
            message,
        } => state.apply_files_failed(generation, request_id, message),
        SearchAction::FlaggedFailed {
            generation,
            request_id,
            message,
            background,
        } => state.apply_flagged_failed(generation, request_id, message, background),
        SearchAction::SetFlaggedSucceeded {
            generation,
            request_id,
            post_id,
        } => {
            if generation == state.workspace_generation {
                state.bookmark_requests.complete(&post_id, request_id);
            }
        }
        SearchAction::SetFlaggedFailed(generation, request_id, post_id, message) => {
            if let Some(previous_flagged) =
                state.apply_set_flagged_failed((generation, request_id), post_id, message)
                && previous_flagged
                && matches!(&state.overlay, Overlay::Search(m) if m.tab == SearchTab::Saved)
            {
                return load_saved_posts_effect(state);
            }
        }
        SearchAction::SearchLoaded { .. }
        | SearchAction::FilesLoaded { .. }
        | SearchAction::FlaggedLoaded { .. } => {}
    }
    Vec::new()
}
