//! Interactive keyboard, paste, selection, and confirmation handlers for `Overlay::DmPicker`.

use kerm_chat_core::{
    lookup::{DmPickerItem, ToggleGmPeerOutcome, build_gm_participant_ids, toggle_gm_peer},
    model::MAX_GM_PEERS,
};
use kerm_tui::{
    CommonGlobalAction, DispatchOutcome,
    event::{KeyCode, KeyEvent, Modifiers},
    handle_filterable_picker_key, wrap_index,
};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    active_server_target, create_dm_with_user, open_existing_dm, search_group_channels_effect,
    search_users_effect,
};
use crate::{
    action::{
        Effect, QueryEffect, overlays::apply_filterable_picker_outcome,
        params::CreateGroupChannelParams,
    },
    state::{AppState, Overlay},
};

/// Handles bracketed paste while [`Overlay::DmPicker`] is open.
pub(in crate::action) fn paste_dm_picker_input(state: &mut AppState, text: &str) -> Vec<Effect> {
    let Overlay::DmPicker(picker) = &mut state.overlay else {
        return Vec::new();
    };
    kerm_tui::apply_line_paste(&mut picker.query, text, true);
    handle_dm_query_changed(state)
}

/// Handles keyboard input while [`Overlay::DmPicker`] is open.
pub(in crate::action) fn handle_dm_picker_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    if matches!(
        common_outcome,
        DispatchOutcome::Matched(CommonGlobalAction::FocusNext)
    ) {
        toggle_highlighted_gm_peer(state);
        return Vec::new();
    }
    if key.code == KeyCode::Backspace
        && key.modifiers == Modifiers::NONE
        && pop_selected_peer_on_empty_query(state)
    {
        return Vec::new();
    }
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

fn pop_selected_peer_on_empty_query(state: &mut AppState) -> bool {
    let Overlay::DmPicker(picker) = &mut state.overlay else {
        return false;
    };
    if picker.query.is_empty() && !picker.selected_peers.is_empty() {
        picker.selected_peers.pop();
        picker.limit_notice = None;
        return true;
    }
    false
}

fn toggle_highlighted_gm_peer(state: &mut AppState) {
    let user_id = match &state.overlay {
        Overlay::DmPicker(picker) => {
            let items = state.dm_picker_items(picker);
            let idx = picker.selected.min(items.len().saturating_sub(1));
            match items.get(idx) {
                Some(DmPickerItem::User(c)) => Some(c.user.id),
                Some(DmPickerItem::GroupMessage(_)) | None => None,
            }
        }
        _ => return,
    };
    let Some(user_id) = user_id else {
        return;
    };
    let me_id = state.me.as_ref().map(|m| m.id);
    let had_query = match &mut state.overlay {
        Overlay::DmPicker(picker) => apply_gm_peer_toggle(picker, user_id, me_id),
        _ => return,
    };
    if had_query {
        let next_id = state.next_dm_search_request_id();
        if let Overlay::DmPicker(picker) = &mut state.overlay {
            picker.request_id = next_id;
        }
    }
}

fn apply_gm_peer_toggle(
    picker: &mut crate::state::DmPickerState,
    user_id: Uuid,
    me_id: Option<Uuid>,
) -> bool {
    match toggle_gm_peer(&mut picker.selected_peers, user_id, me_id) {
        ToggleGmPeerOutcome::Added => {
            let had_query = !picker.query.is_empty();
            picker.limit_notice = None;
            picker.query.clear();
            picker.selected = 0;
            picker.group_results.clear();
            picker.group_loading = false;
            if had_query {
                picker.loading = false;
            }
            had_query
        }
        ToggleGmPeerOutcome::Removed => {
            picker.limit_notice = None;
            false
        }
        ToggleGmPeerOutcome::LimitReached => {
            picker.limit_notice =
                Some(t!("dm_picker.limit_reached", max = MAX_GM_PEERS).into_owned());
            false
        }
        ToggleGmPeerOutcome::SelfNotAllowed => {
            picker.limit_notice = Some(t!("dm_picker.self_not_allowed_gm").into_owned());
            false
        }
    }
}

fn handle_dm_query_changed(state: &mut AppState) -> Vec<Effect> {
    let request_id = state.next_dm_search_request_id();
    let (query, search_groups) = {
        let Overlay::DmPicker(picker) = &mut state.overlay else {
            return Vec::new();
        };
        picker.limit_notice = None;
        picker.selected = 0;
        picker.request_id = request_id;
        let trimmed = picker.query.trim().trim_start_matches('@').to_owned();
        if trimmed.is_empty() {
            picker.loading = false;
            picker.group_loading = false;
            picker.group_results.clear();
            return Vec::new();
        }
        let search_groups = picker.selected_peers.is_empty();
        picker.loading = true;
        picker.group_loading = search_groups;
        (trimmed, search_groups)
    };
    let mut effects = search_users_effect(state, request_id, query.clone(), false, None);
    if search_groups {
        effects.extend(search_group_channels_effect(state, request_id, query));
    }
    effects
}

/// Moves the highlighted row inside [`Overlay::DmPicker`] by `delta` with wrap-around.
pub(in crate::action) fn move_dm_picker_selection(state: &mut AppState, delta: isize) {
    let (count, selected) = match &state.overlay {
        Overlay::DmPicker(picker) => (state.dm_picker_items(picker).len(), picker.selected),
        _ => return,
    };
    if let (Overlay::DmPicker(picker), Some(idx)) =
        (&mut state.overlay, wrap_index(selected, delta, count))
    {
        picker.selected = idx;
    }
}

enum PickerConfirmTarget {
    DirectUser(Uuid),
    ExistingGroup(Box<kerm_chat_api::models::channel::Channel>),
    CreateGroup(Vec<Uuid>),
}

/// Handles a mouse left-click on row `idx` inside [`Overlay::DmPicker`]: opens the row
/// directly when no GM peers are selected, or toggles that user in `selected_peers` otherwise.
pub(in crate::action) fn click_dm_picker_row(state: &mut AppState, idx: usize) -> Vec<Effect> {
    let multi_select = match &mut state.overlay {
        Overlay::DmPicker(picker) => {
            picker.selected = idx;
            !picker.selected_peers.is_empty()
        }
        _ => return Vec::new(),
    };
    if multi_select {
        toggle_highlighted_gm_peer(state);
        Vec::new()
    } else {
        confirm_dm_picker(state)
    }
}

/// Confirms [`Overlay::DmPicker`], opening a 1-on-1 DM, opening an existing GM, or creating a GM.
fn confirm_dm_picker(state: &mut AppState) -> Vec<Effect> {
    let Some(target) = resolve_confirm_target(state) else {
        return Vec::new();
    };
    let Overlay::DmPicker(picker) = state.take_overlay() else {
        return Vec::new();
    };
    match target {
        PickerConfirmTarget::DirectUser(user_id) => {
            create_dm_with_user(state, user_id, picker.pending_message)
        }
        PickerConfirmTarget::ExistingGroup(channel) => {
            let channel_id = channel.id;
            state.ensure_channel_entry(*channel);
            open_existing_dm(state, channel_id, picker.pending_message)
        }
        PickerConfirmTarget::CreateGroup(selected_peers) => {
            create_group_with_peers(state, &selected_peers, picker.pending_message)
        }
    }
}

fn resolve_confirm_target(state: &AppState) -> Option<PickerConfirmTarget> {
    let Overlay::DmPicker(picker) = &state.overlay else {
        return None;
    };
    match picker.selected_peers.as_slice() {
        [] => {
            let items = state.dm_picker_items(picker);
            let idx = picker.selected.min(items.len().saturating_sub(1));
            match items.get(idx)? {
                DmPickerItem::User(c) => Some(PickerConfirmTarget::DirectUser(c.user.id)),
                DmPickerItem::GroupMessage(ch) => {
                    Some(PickerConfirmTarget::ExistingGroup(Box::new((*ch).clone())))
                }
            }
        }
        [single] => Some(PickerConfirmTarget::DirectUser(*single)),
        many => Some(PickerConfirmTarget::CreateGroup(many.to_vec())),
    }
}

fn create_group_with_peers(
    state: &AppState,
    selected_peers: &[Uuid],
    pending_message: Option<String>,
) -> Vec<Effect> {
    let (Some((subdomain, _)), Some(me)) = (active_server_target(state), state.me.as_ref()) else {
        return Vec::new();
    };
    let user_ids = build_gm_participant_ids(me.id, selected_peers);
    vec![Effect::Query(QueryEffect::CreateGroupChannel(
        CreateGroupChannelParams {
            generation: state.workspace_generation,
            subdomain,
            user_ids,
            pending_message,
        },
    ))]
}
