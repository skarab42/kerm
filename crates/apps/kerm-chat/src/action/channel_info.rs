//! TEA lifecycle, tick debounce, and mouse handlers for the Channel Info & Members panel.

mod files;
mod input;
mod members;
mod mutations;
mod reduce;
mod types;

use kerm_chat_api::models::user::CurrentUser;
use kerm_chat_core::{channel_info::ChannelInfoTab, search::FileTypeFilter};
use ratatui::layout::Position;
use rust_i18n::t;
use uuid::Uuid;

use self::files::{click_files_row, ensure_channel_files_loaded, set_channel_file_filter};
pub(crate) use self::types::{
    ChannelFilesLoadParams, ChannelInfoAction, ChannelInfoEffect, ChannelInfoFailureKind,
    ChannelInfoOrigin, ChannelInfoTarget,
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
    let mut effects = vec![effect];
    effects.extend(ensure_channel_files_loaded(state));
    effects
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

/// Handles mouse clicks on Channel Info tab headers, filter input, and file-type chips.
pub(super) fn handle_channel_info_chrome_click(
    state: &mut AppState,
    regions: &LayoutRegions,
    pos: Position,
) -> Option<Vec<Effect>> {
    let (active_tab, has_confirm, has_add_member) = match &state.overlay {
        Overlay::ChannelInfo(modal) => (
            modal.active_tab,
            modal.pending_confirm.is_some(),
            modal.add_member.is_some(),
        ),
        _ => return None,
    };
    if has_confirm {
        return Some(Vec::new());
    }
    for (&tab, rect) in ChannelInfoTab::ALL
        .iter()
        .zip(regions.channel_info_tabs.iter())
    {
        if rect.contains(pos) {
            if let Overlay::ChannelInfo(modal) = &mut state.overlay {
                modal.set_tab(tab);
            }
            return Some(ensure_channel_files_loaded(state));
        }
    }
    if active_tab == ChannelInfoTab::Members
        && !has_add_member
        && regions.channel_info_filter.contains(pos)
    {
        if let Overlay::ChannelInfo(modal) = &mut state.overlay {
            modal.filter_focused = true;
        }
        return Some(Vec::new());
    }
    if active_tab == ChannelInfoTab::Files {
        for (&filter, rect) in FileTypeFilter::ALL
            .iter()
            .zip(regions.channel_info_file_chips.iter())
        {
            if rect.contains(pos) {
                return Some(set_channel_file_filter(state, filter));
            }
        }
    }
    None
}

/// Handles mouse clicks inside the Channel Info list body (Info quick actions, Add Member,
/// Members rows, or Files rows).
pub(super) fn handle_channel_info_list_click(
    state: &mut AppState,
    regions: &LayoutRegions,
    pos: Position,
) -> Vec<Effect> {
    if !regions.overlay_list.contains(pos) {
        return Vec::new();
    }
    let rel_y = usize::from(pos.y.saturating_sub(regions.overlay_list.y));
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
    let visual_idx = regions.overlay_list_offset.saturating_add(rel_y);
    match tab {
        ChannelInfoTab::Info => activate_quick_action(state, visual_idx),
        ChannelInfoTab::Members if in_add_mode => execute_add_member_candidate(state, visual_idx),
        ChannelInfoTab::Members => click_members_row(state, visual_idx),
        ChannelInfoTab::Files => {
            let file_idx = regions.overlay_list_offset.saturating_add(rel_y / 2);
            click_files_row(state, file_idx)
        }
    }
}

/// Handles mouse wheel scrolling inside [`Overlay::ChannelInfo`].
pub(super) fn scroll_channel_info(state: &mut AppState, delta: isize) -> Vec<Effect> {
    move_channel_info_selection(state, delta)
}
