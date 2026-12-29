//! Saved/flagged posts and bookmark toggle TEA handlers for the global Search & Saved modal.

use rust_i18n::t;
use uuid::Uuid;

use super::{
    active_team, mentions::load_mentions_effect, submit_file_search_query, submit_search_query,
};
use crate::{
    action::{
        Effect, PostEffect, QueryEffect,
        params::{FlaggedPostsParams, SetPostFlaggedParams},
    },
    state::{AppState, Overlay, SearchModalState, SearchTab},
};

/// Opens the global Search & Saved modal on the Saved tab and loads flagged posts.
pub(in crate::action) fn open_saved_modal(state: &mut AppState) -> Vec<Effect> {
    let modal = SearchModalState::open_saved(&state.theme, &state.keymap.common);
    state.open_overlay(Overlay::Search(Box::new(modal)));
    load_saved_posts_effect(state)
}

/// Toggles bookmark/flag status on the currently selected post in `Messages` or `ThreadMessages`.
pub(in crate::action) fn toggle_bookmark_selected_post(
    state: &mut AppState,
    in_thread: bool,
) -> Vec<Effect> {
    let Some(post) = state.selected_post(in_thread) else {
        return Vec::new();
    };
    if post.is_ephemeral() {
        state.set_info(state.ephemeral_action_unsupported_notice());
        return Vec::new();
    }
    let post_id = post.id;
    emit_set_flagged(state, post_id, !state.flagged_post_ids.contains(&post_id))
}

pub(super) fn emit_set_flagged(state: &mut AppState, post_id: Uuid, flagged: bool) -> Vec<Effect> {
    let (Some(me_id), Some(server)) = (state.me.as_ref().map(|m| m.id), state.active_server())
    else {
        return Vec::new();
    };
    let (subdomain, generation) = (server.name.clone(), state.workspace_generation);
    let _ = state.next_flagged_request_id();
    let request_id = state.bookmark_requests.start(post_id, !flagged);
    let msg = if flagged {
        state.flagged_post_ids.insert(post_id);
        t!("search.post_saved")
    } else {
        state.flagged_post_ids.remove(&post_id);
        t!("search.post_unsaved")
    };
    state.set_info(msg.into_owned());
    let params = SetPostFlaggedParams {
        generation,
        request_id,
        subdomain,
        user_id: me_id,
        post_id,
        flagged,
    };
    vec![Effect::Post(PostEffect::SetPostFlagged(params))]
}

pub(super) fn unsave_selected_post(state: &mut AppState) -> Vec<Effect> {
    let Overlay::Search(modal) = &state.overlay else {
        return Vec::new();
    };
    if modal.loading || modal.tab != SearchTab::Saved {
        return Vec::new();
    }
    let visible = state.search_modal_visible_posts(modal);
    let Some(post_id) = visible
        .get(modal.selected.min(visible.len().saturating_sub(1)))
        .map(|p| p.id)
    else {
        return Vec::new();
    };
    let effects = emit_set_flagged(state, post_id, false);
    if !effects.is_empty() {
        if let Overlay::Search(modal) = &mut state.overlay {
            modal.saved_posts.retain(|p| p.id != post_id);
        }
        let len = match &state.overlay {
            Overlay::Search(modal) => state.search_modal_visible_posts(modal).len(),
            _ => 0,
        };
        if let Overlay::Search(modal) = &mut state.overlay {
            modal.selected = modal.selected.min(len.saturating_sub(1));
        }
    }
    effects
}

pub(super) fn load_saved_posts_effect(state: &mut AppState) -> Vec<Effect> {
    let Some((subdomain, team_id)) = active_team(state) else {
        return Vec::new();
    };
    let (generation, request_id) = (state.workspace_generation, state.next_flagged_request_id());
    if let Overlay::Search(modal) = &mut state.overlay {
        modal.loading = true;
        modal.request_id = request_id;
    }
    let params = FlaggedPostsParams {
        generation,
        request_id,
        subdomain,
        team_id,
        background: false,
    };
    vec![Effect::Query(QueryEffect::LoadFlaggedPosts(params))]
}

/// Emits a background flagged-posts reload without clobbering an active Search tab query.
pub(in crate::action) fn refresh_flagged_posts_background(state: &mut AppState) -> Option<Effect> {
    let (subdomain, team_id) = active_team(state)?;
    let (generation, request_id) = (state.workspace_generation, state.next_flagged_request_id());
    if let Overlay::Search(modal) = &mut state.overlay
        && modal.tab == SearchTab::Saved
    {
        modal.request_id = request_id;
    }
    Some(Effect::Query(QueryEffect::LoadFlaggedPosts(
        FlaggedPostsParams {
            generation,
            request_id,
            subdomain,
            team_id,
            background: true,
        },
    )))
}

/// Switches the active Search modal tab to `target`, fencing any in-flight request on the
/// departing tab and triggering or debouncing a search when switching to a tab whose query changed.
pub(in crate::action) fn switch_search_tab_to(
    state: &mut AppState,
    target: SearchTab,
) -> Vec<Effect> {
    let (previous, was_initial_loading, was_any_loading) = match &state.overlay {
        Overlay::Search(m) => {
            if m.tab == target {
                return Vec::new();
            }
            (
                m.tab,
                m.loading,
                m.loading
                    || m.pagination.loading_more
                    || m.file_search.pagination.loading_more
                    || m.mentions.pagination.loading_more,
            )
        }
        _ => return Vec::new(),
    };
    let fence_id = was_any_loading.then(|| state.next_search_request_id());
    state.keymap.reset_pending();
    let theme = state.theme;
    let Overlay::Search(modal) = &mut state.overlay else {
        return Vec::new();
    };
    if let Some(id) = fence_id {
        match previous {
            SearchTab::Files => modal.file_search.request_id = id,
            SearchTab::Mentions => modal.mentions.request_id = id,
            SearchTab::Search | SearchTab::Saved => modal.request_id = id,
        }
    }
    if was_initial_loading {
        if previous == SearchTab::Search {
            modal.submitted_query.clear();
        } else if previous == SearchTab::Files {
            modal.file_search.submitted_query.clear();
        }
    }
    modal.tab = target;
    modal.configure_input(&theme, &state.keymap.common);
    modal.reset_operator_completion();
    modal.selected = 0;
    modal.loading = false;
    modal.pagination.loading_more = false;
    modal.file_search.pagination.loading_more = false;
    modal.mentions.pagination.loading_more = false;
    modal.debounce_ticks = 0;

    enter_search_tab(state, previous, target)
}

fn enter_search_tab(state: &mut AppState, previous: SearchTab, target: SearchTab) -> Vec<Effect> {
    let Overlay::Search(m) = &state.overlay else {
        return Vec::new();
    };
    let trimmed = m.query().trim().to_owned();
    let saved_loaded = m.saved_loaded;
    let mentions_loaded = m.mentions.loaded;
    let same_query = match target {
        SearchTab::Search => trimmed == m.submitted_query,
        SearchTab::Files => trimmed == m.file_search.submitted_query,
        SearchTab::Mentions | SearchTab::Saved => true,
    };
    match target {
        SearchTab::Mentions if !mentions_loaded => load_mentions_effect(state),
        SearchTab::Saved if !saved_loaded => load_saved_posts_effect(state),
        SearchTab::Search if !same_query => enter_messages_tab(state, previous, trimmed.is_empty()),
        SearchTab::Files if !same_query => enter_files_tab(state, trimmed.is_empty()),
        SearchTab::Mentions | SearchTab::Saved | SearchTab::Search | SearchTab::Files => Vec::new(),
    }
}

fn enter_messages_tab(state: &mut AppState, previous: SearchTab, empty: bool) -> Vec<Effect> {
    if empty || matches!(previous, SearchTab::Saved | SearchTab::Mentions) {
        let next_id = state.next_search_request_id();
        if let Overlay::Search(m) = &mut state.overlay {
            m.reset_search_results(next_id);
        }
        Vec::new()
    } else {
        submit_search_query(state)
    }
}

fn enter_files_tab(state: &mut AppState, empty: bool) -> Vec<Effect> {
    if empty {
        let next_id = state.next_search_request_id();
        if let Overlay::Search(m) = &mut state.overlay {
            m.reset_file_results(next_id);
        }
        Vec::new()
    } else {
        submit_file_search_query(state)
    }
}
