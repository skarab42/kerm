//! Saved/flagged posts and bookmark toggle TEA handlers for the global Search & Saved modal.

use rust_i18n::t;
use uuid::Uuid;

use super::{active_team, submit_search_query_reset_check};
use crate::{
    action::{
        Effect, PostEffect, QueryEffect,
        params::{FlaggedPostsParams, SetPostFlaggedParams},
    },
    state::{AppState, Overlay, SearchModalState, SearchTab},
};

/// Opens the global Search & Saved modal on the Saved tab and loads flagged posts.
pub(in crate::action) fn open_saved_modal(state: &mut AppState) -> Vec<Effect> {
    let modal = SearchModalState::open_saved(&state.theme);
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
        state.set_info(t!("messages.ephemeral_action_unsupported").into_owned());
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

pub(super) fn switch_search_tab(state: &mut AppState) -> Vec<Effect> {
    let (reset_search, was_initial_loading, was_any_loading) = match &state.overlay {
        Overlay::Search(m) => (
            submit_search_query_reset_check(m),
            m.loading,
            m.loading || m.pagination.loading_more,
        ),
        _ => return Vec::new(),
    };
    let next_id = (reset_search || was_any_loading).then(|| state.next_search_request_id());
    let theme = state.theme;
    let Overlay::Search(modal) = &mut state.overlay else {
        return Vec::new();
    };
    modal.tab = modal.tab.toggled();
    modal.configure_input(&theme);
    modal.selected = 0;
    modal.loading = false;
    modal.pagination.loading_more = false;
    if let Some(id) = next_id {
        modal.request_id = id;
    }
    if modal.tab == SearchTab::Saved {
        modal.debounce_ticks = 0;
        if was_initial_loading {
            modal.submitted_query.clear();
        }
        if !modal.saved_loaded {
            return load_saved_posts_effect(state);
        }
    } else if reset_search && let Some(id) = next_id {
        modal.reset_search_results(id);
    }
    Vec::new()
}
