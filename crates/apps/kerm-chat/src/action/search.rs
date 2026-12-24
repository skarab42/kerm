//! TEA handlers for global workspace search, paginated loading, saved/flagged posts, and bookmarks.

mod input;
mod saved;

use kerm_tui::{local_utc_offset_seconds, wrap_index};
use rust_i18n::t;

use self::saved::{load_saved_posts_effect, switch_search_tab, unsave_selected_post};
pub(super) use self::{
    input::{handle_search_modal_key, is_blocked_single_line_newline, paste_search_input},
    saved::{open_saved_modal, refresh_flagged_posts_background, toggle_bookmark_selected_post},
};
use super::{Effect, QueryEffect, SearchAction, jump::jump_to_post, params::SearchPostsParams};
use crate::state::{AppState, Overlay, SearchModalState, SearchTab};

/// Remaining rows from the bottom of search results that trigger automatic next-page prefetch.
const SEARCH_PREFETCH_THRESHOLD: usize = 3;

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
        if modal.tab == SearchTab::Search {
            let next_id = state.next_search_request_id();
            if let Overlay::Search(modal) = &mut state.overlay {
                modal.reset_search_results(next_id);
            }
        }
    }
    Vec::new()
}

/// Advances the live search debounce timer on each UI tick, submitting when it reaches zero.
pub(super) fn tick_search_debounce(state: &mut AppState) -> Vec<Effect> {
    if let Overlay::Search(m) = &mut state.overlay
        && m.tab == SearchTab::Search
        && m.debounce_ticks > 0
    {
        m.debounce_ticks -= 1;
        if m.debounce_ticks == 0 {
            return submit_search_query(state);
        }
    }
    Vec::new()
}

/// Moves the selected index across visible search/saved results with wrap-around, prefetching
/// the next search results page when navigating near the bottom of the list.
pub(super) fn move_search_selection(state: &mut AppState, delta: isize) -> Vec<Effect> {
    let len = match &state.overlay {
        Overlay::Search(modal) => state.search_modal_visible_posts(modal).len(),
        _ => return Vec::new(),
    };
    if let Overlay::Search(modal) = &mut state.overlay
        && let Some(idx) = wrap_index(modal.selected, delta, len)
    {
        modal.selected = idx;
    }
    maybe_prefetch_next_search_page(state)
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
    let Some((subdomain, team_id)) = active_team(state) else {
        return Vec::new();
    };
    let (generation, request_id) = (state.workspace_generation, state.next_search_request_id());
    let Overlay::Search(modal) = &mut state.overlay else {
        return Vec::new();
    };
    let next_page = modal.pagination.page.saturating_add(1);
    let terms = modal.submitted_query.clone();
    modal.pagination.loading_more = true;
    modal.request_id = request_id;
    let params = SearchPostsParams {
        generation,
        request_id,
        subdomain,
        team_id,
        terms,
        page: next_page,
        time_zone_offset: Some(local_utc_offset_seconds()),
    };
    vec![Effect::Query(QueryEffect::SearchPosts(params))]
}

fn confirm_search_modal(state: &mut AppState) -> Vec<Effect> {
    let should_submit = match &state.overlay {
        Overlay::Search(modal) if modal.loading => return Vec::new(),
        Overlay::Search(modal) if modal.tab == SearchTab::Search => {
            let trimmed = modal.query().trim();
            !trimmed.is_empty() && (trimmed != modal.submitted_query || modal.results.is_empty())
        }
        Overlay::Search(_) => false,
        _ => return Vec::new(),
    };
    if should_submit {
        submit_search_query(state)
    } else {
        jump_to_selected_search_post(state)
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

fn submit_search_query_reset_check(modal: &SearchModalState) -> bool {
    modal.tab == SearchTab::Saved && modal.query().trim() != modal.submitted_query
}

fn submit_search_query(state: &mut AppState) -> Vec<Effect> {
    let Some((subdomain, team_id)) = active_team(state) else {
        return Vec::new();
    };
    let (generation, request_id) = (state.workspace_generation, state.next_search_request_id());
    let Overlay::Search(modal) = &mut state.overlay else {
        return Vec::new();
    };
    let terms = modal.query().trim().to_owned();
    if terms.is_empty() {
        return Vec::new();
    }
    modal.submitted_query.clone_from(&terms);
    modal.results.clear();
    modal.matches.clear();
    modal.pagination.reset();
    modal.limitations.search = false;
    modal.debounce_ticks = 0;
    modal.loading = true;
    modal.request_id = request_id;
    modal.selected = 0;
    let params = SearchPostsParams {
        generation,
        request_id,
        subdomain,
        team_id,
        terms,
        page: 0,
        time_zone_offset: Some(local_utc_offset_seconds()),
    };
    vec![Effect::Query(QueryEffect::SearchPosts(params))]
}

/// Applies async search, flagged-post load, and bookmark-toggle failure actions.
pub(super) fn reduce_search(state: &mut AppState, action: SearchAction) -> Vec<Effect> {
    match action {
        SearchAction::SearchLoaded {
            generation,
            request_id,
            page,
            results,
            users,
        } => state.apply_search_loaded((generation, request_id), page, *results, users),
        SearchAction::FlaggedLoaded {
            generation,
            request_id,
            posts,
            users,
            background,
        } => state.apply_flagged_loaded((generation, request_id), &posts, users, background),
        SearchAction::SearchFailed {
            generation,
            request_id,
            message,
        } => state.apply_search_failed(generation, request_id, message),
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
    }
    Vec::new()
}
