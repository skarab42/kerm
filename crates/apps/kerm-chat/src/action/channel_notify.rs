//! Per-channel notification preferences modal lifecycle, key/mouse handlers, and API response reducer.

use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::{
    ChannelMarkUnread, ChannelNotifyProps, UpdateChannelNotifyPropsRequest,
    models::channel::ChannelMember,
};
use kerm_chat_core::sidebar::{
    MuteLookup, ResolvedMuteTarget, resolve_mute_target as core_resolve_mute_target,
};
use kerm_tui::{CommonNavAction, DispatchOutcome};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    Effect, PostEffect,
    mute::channel_display_label,
    params::{ChannelNotifyOrigin, ChannelNotifyPropsParams},
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ChannelNotifyState, Overlay},
};

/// Opens [`Overlay::ChannelNotify`] populated with the current `notify_props` of `channel_id`.
pub(super) fn open_channel_notify_modal(state: &mut AppState, channel_id: Uuid) {
    let props = state.members.get(&channel_id).map_or_else(
        ChannelNotifyProps::default,
        ChannelMember::parsed_notify_props,
    );
    let muted_by_category = state
        .categories
        .iter()
        .find(|cat| cat.kind == "custom" && cat.muted && cat.channel_ids.contains(&channel_id))
        .map(|cat| cat.display_name.clone());
    let channel_label = channel_display_label(state, channel_id);
    state.open_overlay(Overlay::ChannelNotify(Box::new(ChannelNotifyState {
        channel_id,
        channel_label,
        props,
        selected: 0,
        saving: false,
        error: None,
        muted_by_category,
    })));
}

/// Opens [`Overlay::ChannelNotify`] for the sidebar's selected channel row (no-op on non-channel rows).
pub(super) fn open_selected_sidebar_channel_notify(state: &mut AppState) -> Vec<Effect> {
    if let Some(channel_id) = state.selected_channel_id() {
        open_channel_notify_modal(state, channel_id);
    }
    Vec::new()
}

/// Executes `/notify channel [target]`.
pub(super) fn cmd_notify_channel(state: &mut AppState, target: Option<&str>) -> Vec<Effect> {
    let Some(raw) = target.map(str::trim).filter(|s| !s.is_empty()) else {
        let Some(channel_id) = state.active_channel_id else {
            state.set_error(t!("channel_notify.no_active_channel").into_owned());
            return Vec::new();
        };
        open_channel_notify_modal(state, channel_id);
        return Vec::new();
    };
    let lookup = MuteLookup {
        channel_entries: &state.channel_entries,
        categories: &state.categories,
        users: &state.users,
        me_id: state.me.as_ref().map(|m| m.id),
    };
    match core_resolve_mute_target(raw, &lookup) {
        Some(ResolvedMuteTarget::Channel(id)) => open_channel_notify_modal(state, id),
        Some(ResolvedMuteTarget::Category(_)) => {
            state.set_error(t!("channel_notify.category_unsupported").into_owned());
        }
        None => {
            let safe = sanitize_terminal_text(raw);
            state.set_error(
                t!("channel_notify.target_not_found", query = safe.as_str()).into_owned(),
            );
        }
    }
    Vec::new()
}

/// Handles keyboard input while [`Overlay::ChannelNotify`] is open.
pub(super) fn handle_channel_notify_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let saving = matches!(&state.overlay, Overlay::ChannelNotify(modal) if modal.saving);
    if !saving
        && key.code == KeyCode::Char(' ')
        && !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
    {
        if let Overlay::ChannelNotify(modal) = &mut state.overlay {
            modal.cycle_selected(1);
        }
        return Vec::new();
    }
    let DispatchOutcome::Matched(action) = state.keymap.common.nav.dispatch(key) else {
        return Vec::new();
    };
    if action == CommonNavAction::Cancel {
        state.dismiss_overlay();
        return Vec::new();
    }
    if saving {
        return Vec::new();
    }
    match action {
        CommonNavAction::MoveUp => move_channel_notify(state, -1),
        CommonNavAction::MoveDown => move_channel_notify(state, 1),
        CommonNavAction::MoveLeft => {
            if let Overlay::ChannelNotify(modal) = &mut state.overlay {
                modal.cycle_selected(-1);
            }
        }
        CommonNavAction::MoveRight => {
            if let Overlay::ChannelNotify(modal) = &mut state.overlay {
                modal.cycle_selected(1);
            }
        }
        CommonNavAction::Confirm => return submit_channel_notify(state),
        _ => {}
    }
    Vec::new()
}

/// Moves the highlighted row inside [`Overlay::ChannelNotify`] when not saving.
pub(super) fn move_channel_notify(state: &mut AppState, delta: isize) {
    if let Overlay::ChannelNotify(modal) = &mut state.overlay
        && !modal.saving
    {
        modal.move_by(delta);
    }
}

/// Selects and cycles a preference row on mouse click when not saving.
pub(super) fn click_channel_notify_row(state: &mut AppState, idx: usize) {
    if let Overlay::ChannelNotify(modal) = &mut state.overlay
        && !modal.saving
        && idx < ChannelNotifyState::ROW_COUNT
    {
        modal.selected = idx;
        modal.cycle_selected(1);
    }
}

fn submit_channel_notify(state: &mut AppState) -> Vec<Effect> {
    let (Some(subdomain), Some(user_id)) = (
        state.active_server().map(|s| s.name.clone()),
        state.me.as_ref().map(|m| m.id),
    ) else {
        return Vec::new();
    };
    let Overlay::ChannelNotify(modal) = &mut state.overlay else {
        return Vec::new();
    };
    let request =
        UpdateChannelNotifyPropsRequest::from_props(modal.channel_id, user_id, modal.props);
    modal.saving = true;
    modal.error = None;
    vec![Effect::Post(PostEffect::UpdateChannelNotifyProps(
        ChannelNotifyPropsParams {
            generation: state.workspace_generation,
            subdomain,
            request,
            origin: ChannelNotifyOrigin::PreferencesModal,
        },
    ))]
}

/// Applies a confirmed per-channel `notify_props` update (both quick mute/unmute and modal save).
pub(super) fn apply_channel_notify_props_updated(
    state: &mut AppState,
    generation: u64,
    request: UpdateChannelNotifyPropsRequest,
    origin: ChannelNotifyOrigin,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    upsert_member_notify_props(state, &request);
    state.rebuild_sidebar();
    let label = channel_display_label(state, request.channel_id);
    let msg = confirm_channel_notify_update(state, &request, origin, &label);
    state.set_info(msg);
    super::notify::sync_window_title(state)
        .into_iter()
        .collect()
}

fn upsert_member_notify_props(state: &mut AppState, request: &UpdateChannelNotifyPropsRequest) {
    if let Some(member) = state.members.get_mut(&request.channel_id) {
        request.apply_to_map(&mut member.notify_props);
        return;
    }
    let Some(me) = &state.me else {
        return;
    };
    let mut notify_props = BTreeMap::new();
    request.apply_to_map(&mut notify_props);
    state.members.insert(
        request.channel_id,
        ChannelMember {
            channel_id: request.channel_id,
            user_id: me.id,
            last_viewed_at: 0,
            msg_count: 0,
            mention_count: 0,
            msg_count_root: 0,
            mention_count_root: 0,
            urgent_mention_count: 0,
            notify_props,
        },
    );
}

fn confirm_channel_notify_update(
    state: &mut AppState,
    request: &UpdateChannelNotifyPropsRequest,
    origin: ChannelNotifyOrigin,
    label: &str,
) -> String {
    match origin {
        ChannelNotifyOrigin::PreferencesModal => {
            if matches!(&state.overlay, Overlay::ChannelNotify(m) if m.channel_id == request.channel_id)
            {
                state.dismiss_overlay();
            }
            t!("channel_notify.saved", channel = label).into_owned()
        }
        ChannelNotifyOrigin::MuteToggle => {
            if request.mark_unread == Some(ChannelMarkUnread::Mention) {
                t!("cmd.channel_muted", channel = label).into_owned()
            } else {
                t!("cmd.channel_unmuted", channel = label).into_owned()
            }
        }
    }
}

/// Handles a failed `PUT .../notify_props` request, surfacing inline errors inside the modal
/// when still open for the same `(generation, channel_id)`.
pub(super) fn apply_channel_notify_props_failed(
    state: &mut AppState,
    generation: u64,
    channel_id: Uuid,
    message: String,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if let Overlay::ChannelNotify(modal) = &mut state.overlay
        && modal.channel_id == channel_id
    {
        modal.saving = false;
        modal.error = Some(message);
    } else {
        state.set_error(message);
    }
    Vec::new()
}
