//! TEA lifecycle, tick debounce, and mouse handlers for the Channel Info & Members panel.

mod input;
mod members;
mod mutations;
mod reduce;
mod types;

use kerm_chat_api::models::user::CurrentUser;
use kerm_chat_core::channel_info::ChannelInfoTab;
use ratatui::layout::Position;
use rust_i18n::t;
use uuid::Uuid;

pub(crate) use self::types::{
    ChannelInfoAction, ChannelInfoEffect, ChannelInfoFailureKind, ChannelInfoOrigin,
    ChannelInfoTarget,
};
pub(super) use self::{
    input::{handle_channel_info_key, paste_channel_info_input},
    members::{
        activate_quick_action, click_members_row, execute_add_member_candidate,
        move_channel_info_selection,
    },
    reduce::reduce_channel_info,
};
use super::Effect;
use crate::state::{AppState, ChannelInfoModalState, LayoutRegions, Overlay};

/// Toggles [`Overlay::ChannelInfo`] for the active channel (opens on `Info`, or closes if open).
pub(super) fn toggle_channel_info_modal(state: &mut AppState) -> Vec<Effect> {
    if matches!(state.overlay, Overlay::ChannelInfo(_)) {
        state.dismiss_overlay();
        return Vec::new();
    }
    open_channel_info_modal(state, None, ChannelInfoTab::Info)
}

/// Opens [`Overlay::ChannelInfo`] for `explicit_channel` (or the active channel) on `tab`.
pub(super) fn open_channel_info_modal(
    state: &mut AppState,
    explicit_channel: Option<Uuid>,
    tab: ChannelInfoTab,
) -> Vec<Effect> {
    let Some(channel_id) = explicit_channel.or(state.active_channel_id) else {
        state.set_error(t!("channel_info.no_channel").into_owned());
        return Vec::new();
    };
    let Some(effect) = build_load_channel_info_effect(state, channel_id) else {
        return Vec::new();
    };
    state.open_overlay(Overlay::ChannelInfo(Box::new(ChannelInfoModalState::open(
        channel_id, tab,
    ))));
    vec![effect]
}

/// Refreshes [`Overlay::ChannelInfo`] in place if it is currently open (e.g., on Pusher event or reconnect).
pub(super) fn reload_open_channel_info(
    state: &AppState,
    event_channel_id: Option<Uuid>,
) -> Vec<Effect> {
    let Some(open_channel_id) = (match &state.overlay {
        Overlay::ChannelInfo(modal) => Some(modal.channel_id),
        _ => None,
    }) else {
        return Vec::new();
    };
    if event_channel_id.is_some_and(|id| id != open_channel_id) {
        return Vec::new();
    }
    build_load_channel_info_effect(state, open_channel_id)
        .into_iter()
        .collect()
}

pub(super) fn build_load_channel_info_effect(state: &AppState, channel_id: Uuid) -> Option<Effect> {
    let server = state.active_server()?;
    let channel_kind = state.channel_kind(channel_id);
    let viewer_is_guest = state.me.as_ref().is_some_and(CurrentUser::is_guest);
    Some(Effect::ChannelInfo(ChannelInfoEffect::LoadChannelInfo {
        target: ChannelInfoTarget {
            generation: state.workspace_generation,
            subdomain: server.name.clone(),
            channel_id,
        },
        channel_kind,
        viewer_is_guest,
    }))
}

/// Advances the Add Member user-search debounce timer on each UI tick.
pub(super) fn tick_add_member_debounce(state: &mut AppState) -> Vec<Effect> {
    let pending = if let Overlay::ChannelInfo(modal) = &mut state.overlay
        && let Some(add) = &mut modal.add_member
        && add.debounce_ticks > 0
    {
        add.debounce_ticks -= 1;
        if add.debounce_ticks == 0 {
            add.loading = true;
            Some((modal.channel_id, add.request_id, add.query.clone()))
        } else {
            None
        }
    } else {
        None
    };
    let Some((channel_id, request_id, query)) = pending else {
        return Vec::new();
    };
    dispatch_add_member_search(state, channel_id, request_id, query)
}

pub(super) fn dispatch_add_member_search(
    state: &AppState,
    channel_id: Uuid,
    request_id: u64,
    query: String,
) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    vec![Effect::ChannelInfo(
        ChannelInfoEffect::SearchAddMemberUsers {
            target: ChannelInfoTarget {
                generation: state.workspace_generation,
                subdomain: server.name.clone(),
                channel_id,
            },
            request_id,
            team_id: server.effective_team_id(),
            query,
        },
    )]
}

/// Handles mouse clicks on Channel Info tab headers and filter input.
pub(super) fn handle_channel_info_chrome_click(
    state: &mut AppState,
    regions: &LayoutRegions,
    pos: Position,
) -> Option<Vec<Effect>> {
    let Overlay::ChannelInfo(modal) = &mut state.overlay else {
        return None;
    };
    if modal.pending_confirm.is_some() {
        return Some(Vec::new());
    }
    if regions.channel_info_tabs[0].contains(pos) {
        modal.set_tab(ChannelInfoTab::Info);
        return Some(Vec::new());
    }
    if regions.channel_info_tabs[1].contains(pos) {
        modal.set_tab(ChannelInfoTab::Members);
        return Some(Vec::new());
    }
    if modal.active_tab == ChannelInfoTab::Members
        && modal.add_member.is_none()
        && regions.channel_info_filter.contains(pos)
    {
        modal.filter_focused = true;
        return Some(Vec::new());
    }
    None
}

/// Handles mouse clicks inside the Channel Info list body (Info quick actions, Add Member, or Members rows).
pub(super) fn handle_channel_info_list_click(
    state: &mut AppState,
    regions: &LayoutRegions,
    pos: Position,
) -> Vec<Effect> {
    if !regions.overlay_list.contains(pos) {
        return Vec::new();
    }
    let rel_y = usize::from(pos.y.saturating_sub(regions.overlay_list.y));
    let visual_idx = regions.overlay_list_offset.saturating_add(rel_y);
    let (tab, in_add_mode, has_confirm) = match &state.overlay {
        Overlay::ChannelInfo(modal) => (
            modal.active_tab,
            modal.add_member.is_some(),
            modal.pending_confirm.is_some(),
        ),
        _ => return Vec::new(),
    };
    if has_confirm {
        return Vec::new();
    }
    match tab {
        ChannelInfoTab::Info | ChannelInfoTab::Files => activate_quick_action(state, visual_idx),
        ChannelInfoTab::Members if in_add_mode => execute_add_member_candidate(state, visual_idx),
        ChannelInfoTab::Members => click_members_row(state, visual_idx),
    }
}

/// Handles mouse wheel scrolling inside [`Overlay::ChannelInfo`].
pub(super) fn scroll_channel_info(state: &mut AppState, delta: isize) -> Vec<Effect> {
    move_channel_info_selection(state, delta)
}
