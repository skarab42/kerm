//! Direct-message user search, `/msg` command flow, and DM/GM picker reducer handlers.

mod picker;

use kerm_chat_api::models::{channel::Channel, user::User};
use rust_i18n::t;
use uuid::Uuid;

pub(super) use self::picker::{
    click_dm_picker_row, handle_dm_picker_key, move_dm_picker_selection, paste_dm_picker_input,
};
use super::{
    DmAction, DraftClearPolicy, Effect, PostEffect, QueryEffect,
    composer_submit::ensure_post_length_within_limit,
    params::{CreateDirectChannelParams, SearchGroupChannelsParams, SearchUsersParams},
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

fn search_group_channels_effect(state: &AppState, request_id: u64, term: String) -> Vec<Effect> {
    let Some((subdomain, _)) = active_server_target(state) else {
        return Vec::new();
    };
    vec![Effect::Query(QueryEffect::SearchGroupChannels(
        SearchGroupChannelsParams {
            generation: state.workspace_generation,
            request_id,
            subdomain,
            term,
        },
    ))]
}

pub(super) fn open_dm_picker(state: &mut AppState, pending_message: Option<String>) -> Vec<Effect> {
    let Some((subdomain, team_id)) = active_server_target(state) else {
        return Vec::new();
    };
    let request_id = state.next_dm_search_request_id();
    state.open_overlay(Overlay::DmPicker(Box::new(DmPickerState {
        loading: true,
        request_id,
        pending_message,
        ..DmPickerState::default()
    })));
    vec![Effect::Query(QueryEffect::ListTeamUsers {
        generation: state.workspace_generation,
        subdomain,
        team_id,
        request_id,
    })]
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
            apply_team_users_loaded(state, generation, request_id, users);
            Vec::new()
        }
        DmAction::UsersSearched {
            generation,
            request_id,
            query,
            users,
            direct_command,
            pending_message,
        } => apply_users_searched(
            state,
            (generation, request_id, direct_command),
            (&query, users),
            pending_message,
        ),
        DmAction::DirectChannelCreated {
            generation,
            channel,
            pending_message,
        }
        | DmAction::GroupChannelCreated {
            generation,
            channel,
            pending_message,
        } => apply_direct_channel_created(state, generation, *channel, pending_message),
        DmAction::GroupChannelsSearched {
            generation,
            request_id,
            channels,
        } => {
            apply_picker_groups(state, generation, request_id, channels);
            Vec::new()
        }
        vis @ (DmAction::ConversationVisibilityUpdated { .. }
        | DmAction::ConversationVisibilityFailed { .. }) => {
            super::dm_visibility::reduce_dm_visibility(state, vis)
        }
        DmAction::Failed(generation, request_id, message) => {
            apply_dm_failed(state, generation, request_id, message)
        }
    }
}

fn apply_users_searched(
    state: &mut AppState,
    (generation, request_id, direct_command): (u64, u64, bool),
    (query, users): (&str, Vec<User>),
    pending_message: Option<String>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    state.insert_users(users.clone());
    if direct_command {
        if request_id != state.dm_search_request_id {
            return Vec::new();
        }
        return handle_direct_command_search(state, query, users, pending_message);
    }
    apply_picker_users(state, request_id, users, true);
    Vec::new()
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

fn apply_team_users_loaded(
    state: &mut AppState,
    generation: u64,
    request_id: u64,
    users: Vec<User>,
) {
    if generation == state.workspace_generation {
        state.insert_users(users.clone());
        apply_picker_users(state, request_id, users, false);
    }
}

fn apply_picker_groups(
    state: &mut AppState,
    generation: u64,
    request_id: u64,
    channels: Vec<Channel>,
) {
    if generation == state.workspace_generation
        && let Overlay::DmPicker(picker) = &mut state.overlay
        && picker.request_id == request_id
    {
        picker.group_results = channels;
        picker.group_loading = false;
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
            request_id,
            results: filtered,
            pending_message,
            ..DmPickerState::default()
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
        picker.group_loading = false;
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
            priority: None,
            draft_policy: DraftClearPolicy::Keep,
        }));
    }
    effects
}
