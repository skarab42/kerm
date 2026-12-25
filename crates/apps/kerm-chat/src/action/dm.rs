//! Direct-message user search, `/msg` command flow, and DM picker modal handlers.

use crossterm::event::KeyEvent;
use kerm_chat_api::models::{channel::Channel, user::User};
use kerm_tui::{handle_filterable_picker_key, wrap_index};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    DmAction, DraftClearPolicy, Effect, PostEffect, QueryEffect,
    composer_submit::ensure_post_length_within_limit,
    overlays::apply_filterable_picker_outcome,
    params::{CreateDirectChannelParams, SearchUsersParams},
    workspace::open_channel_by_id,
};
use crate::state::{AppState, DmPickerState, FocusPane, Overlay};

fn active_server_target(state: &AppState) -> Option<(kerm_chat_api::Subdomain, Uuid)> {
    let server = state.active_server()?;
    Some((server.name.clone(), server.effective_team_id()))
}

/// Executes `/msg` (opens DM picker) or `/msg <user> [text]` (opens or creates DM).
pub(super) fn cmd_msg(
    state: &mut AppState,
    target: Option<&str>,
    text: Option<String>,
) -> Vec<Effect> {
    let needle = target.map_or("", |raw| raw.trim().trim_start_matches('@'));
    if needle.is_empty() {
        return open_dm_picker(state, text);
    }
    if let Some(user_id) = state.find_exact_cached_user(needle) {
        return create_dm_with_user(state, user_id, text);
    }
    if let Some(dm_id) = state.find_dm_by_user(needle) {
        return open_existing_dm(state, dm_id, text);
    }
    let request_id = state.next_dm_search_request_id();
    search_users_effect(state, request_id, needle.to_owned(), true, text)
}

fn search_users_effect(
    state: &AppState,
    request_id: u64,
    term: String,
    direct_command: bool,
    pending_message: Option<String>,
) -> Vec<Effect> {
    let Some((subdomain, team_id)) = active_server_target(state) else {
        return Vec::new();
    };
    vec![Effect::Query(QueryEffect::SearchUsers(SearchUsersParams {
        generation: state.workspace_generation,
        request_id,
        subdomain,
        team_id,
        term,
        direct_command,
        pending_message,
    }))]
}

pub(super) fn open_dm_picker(state: &mut AppState, pending_message: Option<String>) -> Vec<Effect> {
    let Some((subdomain, team_id)) = active_server_target(state) else {
        return Vec::new();
    };
    let request_id = state.next_dm_search_request_id();
    state.open_overlay(Overlay::DmPicker(Box::new(DmPickerState {
        query: String::new(),
        selected: 0,
        loading: true,
        request_id,
        results: Vec::new(),
        pending_message,
    })));
    vec![Effect::Query(QueryEffect::ListTeamUsers {
        generation: state.workspace_generation,
        subdomain,
        team_id,
        request_id,
    })]
}

/// Handles bracketed paste while [`Overlay::DmPicker`] is open.
pub(super) fn paste_dm_picker_input(state: &mut AppState, text: &str) -> Vec<Effect> {
    let Overlay::DmPicker(picker) = &mut state.overlay else {
        return Vec::new();
    };
    kerm_tui::apply_line_paste(&mut picker.query, text, true);
    handle_dm_query_changed(state)
}

/// Handles keyboard input while [`Overlay::DmPicker`] is open.
pub(super) fn handle_dm_picker_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let Overlay::DmPicker(picker) = &mut state.overlay else {
        return Vec::new();
    };
    let action = handle_filterable_picker_key(&mut state.keymap.common, &mut picker.query, key);
    apply_filterable_picker_outcome(
        state,
        action,
        confirm_dm_picker,
        move_dm_picker_selection,
        handle_dm_query_changed,
    )
}

fn handle_dm_query_changed(state: &mut AppState) -> Vec<Effect> {
    let request_id = state.next_dm_search_request_id();
    let query = {
        let Overlay::DmPicker(picker) = &mut state.overlay else {
            return Vec::new();
        };
        picker.selected = 0;
        picker.request_id = request_id;
        let trimmed = picker.query.trim().trim_start_matches('@').to_owned();
        if trimmed.is_empty() {
            picker.loading = false;
            return Vec::new();
        }
        picker.loading = true;
        trimmed
    };
    search_users_effect(state, request_id, query, false, None)
}

/// Moves the highlighted row inside [`Overlay::DmPicker`] by `delta` with wrap-around.
pub(super) fn move_dm_picker_selection(state: &mut AppState, delta: isize) {
    let (count, selected) = match &state.overlay {
        Overlay::DmPicker(picker) => (state.dm_picker_candidates(picker).len(), picker.selected),
        _ => return,
    };
    if let (Overlay::DmPicker(picker), Some(idx)) =
        (&mut state.overlay, wrap_index(selected, delta, count))
    {
        picker.selected = idx;
    }
}

/// Confirms the highlighted candidate in [`Overlay::DmPicker`], opening or creating the DM.
pub(super) fn confirm_dm_picker(state: &mut AppState) -> Vec<Effect> {
    let chosen_user_id = match &state.overlay {
        Overlay::DmPicker(picker) => {
            let candidates = state.dm_picker_candidates(picker);
            let idx = picker.selected.min(candidates.len().saturating_sub(1));
            candidates.get(idx).map(|c| c.user.id)
        }
        _ => return Vec::new(),
    };
    let Some(user_id) = chosen_user_id else {
        return Vec::new();
    };
    let Overlay::DmPicker(picker) = state.take_overlay() else {
        return Vec::new();
    };
    create_dm_with_user(state, user_id, picker.pending_message)
}

/// Dispatches `POST /api/v4/channels/direct` to create or retrieve the DM with `target_user_id`.
pub(super) fn create_dm_with_user(
    state: &mut AppState,
    target_user_id: Uuid,
    pending_message: Option<String>,
) -> Vec<Effect> {
    if let Some(dm_id) = state.existing_dm_for_user(target_user_id) {
        return open_existing_dm(state, dm_id, pending_message);
    }
    let (Some((subdomain, _)), Some(me)) = (active_server_target(state), state.me.as_ref()) else {
        return Vec::new();
    };
    vec![Effect::Query(QueryEffect::CreateDirectChannel(
        CreateDirectChannelParams {
            generation: state.workspace_generation,
            subdomain,
            my_user_id: me.id,
            target_user_id,
            pending_message,
        },
    ))]
}

/// Reduces asynchronous DM user listing, user search, and DM channel creation outcomes.
pub(super) fn reduce_dm(state: &mut AppState, action: DmAction) -> Vec<Effect> {
    match action {
        DmAction::TeamUsersLoaded {
            generation,
            request_id,
            users,
        } => {
            if generation == state.workspace_generation {
                state.insert_users(users.clone());
                apply_picker_users(state, request_id, users, false);
            }
            Vec::new()
        }
        DmAction::UsersSearched {
            generation,
            request_id,
            query,
            users,
            direct_command,
            pending_message,
        } => {
            if generation != state.workspace_generation {
                return Vec::new();
            }
            state.insert_users(users.clone());
            if direct_command {
                if request_id != state.dm_search_request_id {
                    return Vec::new();
                }
                handle_direct_command_search(state, &query, users, pending_message)
            } else {
                apply_picker_users(state, request_id, users, true);
                Vec::new()
            }
        }
        DmAction::DirectChannelCreated {
            generation,
            channel,
            pending_message,
        } => apply_direct_channel_created(state, generation, *channel, pending_message),
        vis @ (DmAction::ConversationVisibilityUpdated { .. }
        | DmAction::ConversationVisibilityFailed { .. }) => {
            super::dm_visibility::reduce_dm_visibility(state, vis)
        }
        DmAction::Failed(generation, request_id, message) => {
            apply_dm_failed(state, generation, request_id, message)
        }
    }
}

fn apply_picker_users(
    state: &mut AppState,
    request_id: u64,
    users: Vec<User>,
    reset_selected: bool,
) {
    if let Overlay::DmPicker(picker) = &mut state.overlay
        && picker.request_id == request_id
    {
        picker.results = users;
        picker.loading = false;
        if reset_selected {
            picker.selected = 0;
        }
    }
}

fn handle_direct_command_search(
    state: &mut AppState,
    query: &str,
    users: Vec<User>,
    pending_message: Option<String>,
) -> Vec<Effect> {
    let filtered: Vec<User> = users.into_iter().filter(|u| u.delete_at == 0).collect();
    let needle = query.trim().trim_start_matches('@');
    if let Some(exact) = filtered
        .iter()
        .find(|u| u.username.eq_ignore_ascii_case(needle))
    {
        return create_dm_with_user(state, exact.id, pending_message);
    }
    if filtered.len() == 1 {
        return create_dm_with_user(state, filtered[0].id, pending_message);
    }
    if filtered.len() > 1 {
        let request_id = state.next_dm_search_request_id();
        state.open_overlay(Overlay::DmPicker(Box::new(DmPickerState {
            query: needle.to_owned(),
            selected: 0,
            loading: false,
            request_id,
            results: filtered,
            pending_message,
        })));
        return Vec::new();
    }
    state.set_error(t!("cmd.msg_not_found", user = query).into_owned());
    Vec::new()
}

fn apply_direct_channel_created(
    state: &mut AppState,
    generation: u64,
    channel: Channel,
    pending_message: Option<String>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let channel_id = channel.id;
    state.ensure_channel_entry(channel);
    let mut effects = open_existing_dm(state, channel_id, pending_message);
    if let Some((subdomain, team_id)) = active_server_target(state) {
        effects.push(Effect::Query(QueryEffect::RefreshChannels {
            generation,
            subdomain,
            team_id,
        }));
    }
    effects
}

fn apply_dm_failed(
    state: &mut AppState,
    generation: u64,
    request_id: Option<u64>,
    message: String,
) -> Vec<Effect> {
    if generation != state.workspace_generation
        || request_id.is_some_and(|id| id != state.dm_search_request_id)
    {
        return Vec::new();
    }
    if let (Some(id), Overlay::DmPicker(picker)) = (request_id, &mut state.overlay) {
        if picker.request_id != id {
            return Vec::new();
        }
        picker.loading = false;
    }
    state.set_error(message);
    Vec::new()
}

fn open_existing_dm(
    state: &mut AppState,
    dm_id: Uuid,
    pending_message: Option<String>,
) -> Vec<Effect> {
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    let mut effects = open_channel_by_id(state, dm_id);
    if let (Some(message), Some((subdomain, _))) = (pending_message, active_server_target(state)) {
        if state.is_channel_deactivated_dm(dm_id) {
            state.set_error(t!("composer.deactivated_dm_blocked").into_owned());
            return effects;
        }
        if !ensure_post_length_within_limit(state, &message) {
            return effects;
        }
        state.clear_unread_divider();
        effects.push(Effect::Post(PostEffect::SendMessage {
            generation: state.workspace_generation,
            subdomain,
            channel_id: dm_id,
            message,
            draft_policy: DraftClearPolicy::Keep,
        }));
    }
    effects
}
