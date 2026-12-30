//! Keyboard, filter, selection, and confirmation handlers for the `/browse` channel browser modal.

use kerm_chat_api::models::channel::{Channel, ChannelType};
use kerm_chat_core::channel_lifecycle::{BrowseChannelFilter, channel_display_name};
use kerm_tui::{
    CommonGlobalAction, CommonModalAction, DispatchOutcome, event::KeyEvent, wrap_index,
};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    Effect, QueryEffect, SessionEffect,
    channel_preview::enter_channel_preview,
    overlays::{PagedPickerOr, PagedPickerOutcome, dispatch_paged_filterable_picker_key_with},
    params::BrowseChannelsParams,
    workspace::open_channel_by_id,
};
use crate::{
    keymap::ChatModalAction,
    state::{AppState, BrowseChannelsModalState, FocusPane, Overlay},
};

/// Dismisses the active overlay and cancels any in-flight debounced browse/switcher search.
///
/// Refuses to dismiss [`Overlay::ConvertGm`] while a conversion request is submitting.
pub(super) fn dismiss_overlay_with_cancel(state: &mut AppState) -> Vec<Effect> {
    if matches!(&state.overlay, Overlay::ConvertGm(m) if m.submitting) {
        return Vec::new();
    }
    let cancel = match &state.overlay {
        Overlay::BrowseChannels(_) => Some(Effect::Query(QueryEffect::CancelBrowseChannels)),
        Overlay::QuickSwitcher(_) => Some(Effect::Query(QueryEffect::CancelSwitcherChannelSearch)),
        _ => None,
    };
    state.dismiss_overlay();
    cancel.into_iter().collect()
}

/// Opens `Overlay::BrowseChannels` and immediately fetches the active workspace's channels.
pub(super) fn open_browse_channels(state: &mut AppState) -> Vec<Effect> {
    open_browse_channels_with(state, BrowseChannelFilter::All, None)
}

/// Opens `Overlay::BrowseChannels` on `filter` with an optional prefilled `query` and immediately
/// dispatches the channel search.
pub(super) fn open_browse_channels_with(
    state: &mut AppState,
    filter: BrowseChannelFilter,
    query: Option<String>,
) -> Vec<Effect> {
    if state.active_server().is_none() {
        return Vec::new();
    }
    let query = query.unwrap_or_default();
    state.open_overlay(Overlay::BrowseChannels(Box::new(
        BrowseChannelsModalState {
            query,
            filter,
            hide_joined: false,
            channels: Vec::new(),
            loading: true,
            error: None,
            selected: 0,
            search_gen: 0,
        },
    )));
    dispatch_browse_search(state, false)
}

#[derive(Clone, Copy)]
enum BrowseExtra {
    CommonModal(CommonModalAction),
    ChatModal(ChatModalAction),
}

fn probe_browse_extra(
    common_modal: &kerm_tui::Keymap<CommonModalAction>,
    modals: &kerm_tui::Keymap<ChatModalAction>,
    seq: &[kerm_tui::KeyInput],
) -> kerm_tui::LayerMatch<BrowseExtra> {
    use CommonModalAction::{FilterNext, FilterPrev};
    common_modal
        .probe_filtered(seq, |a| matches!(a, FilterPrev | FilterNext))
        .map(BrowseExtra::CommonModal)
        .or_else(|| {
            modals
                .probe_filtered(seq, |a| matches!(a, ChatModalAction::ToggleHideJoined))
                .map(BrowseExtra::ChatModal)
        })
}

/// Handles keyboard input while [`Overlay::BrowseChannels`] is open.
pub(super) fn handle_browse_channels_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    match common_outcome {
        DispatchOutcome::Matched(CommonGlobalAction::FocusNext) => {
            return cycle_browse_filter(state, true);
        }
        DispatchOutcome::Matched(CommonGlobalAction::FocusPrev) => {
            return cycle_browse_filter(state, false);
        }
        _ => {}
    }

    let outcome = {
        let modals = &state.keymap.modals;
        let Overlay::BrowseChannels(modal) = &mut state.overlay else {
            return Vec::new();
        };
        dispatch_paged_filterable_picker_key_with(
            &mut state.keymap.common,
            &mut modal.query,
            key,
            |common_modal, seq| probe_browse_extra(common_modal, modals, seq),
        )
    };
    match outcome {
        PagedPickerOr::Extra(BrowseExtra::CommonModal(CommonModalAction::FilterNext)) => {
            cycle_browse_filter(state, true)
        }
        PagedPickerOr::Extra(BrowseExtra::CommonModal(CommonModalAction::FilterPrev)) => {
            cycle_browse_filter(state, false)
        }
        PagedPickerOr::Extra(BrowseExtra::ChatModal(ChatModalAction::ToggleHideJoined)) => {
            toggle_browse_channels_hide_joined(state);
            Vec::new()
        }
        PagedPickerOr::Extra(_) => Vec::new(),
        PagedPickerOr::Picker(picker) => apply_browse_picker_outcome(state, picker),
    }
}

fn apply_browse_picker_outcome(state: &mut AppState, outcome: PagedPickerOutcome) -> Vec<Effect> {
    match outcome {
        PagedPickerOutcome::Cancel => {
            state.dismiss_overlay();
            vec![Effect::Query(QueryEffect::CancelBrowseChannels)]
        }
        PagedPickerOutcome::Confirm => confirm_browse_channels_selection(state),
        PagedPickerOutcome::Move(delta) => {
            move_browse_channels_selection(state, delta);
            Vec::new()
        }
        PagedPickerOutcome::Page(dir) => {
            move_browse_channels_selection(state, dir * 5);
            Vec::new()
        }
        PagedPickerOutcome::HalfPage(dir) => {
            move_browse_channels_selection(state, dir * 3);
            Vec::new()
        }
        PagedPickerOutcome::JumpTop | PagedPickerOutcome::JumpBottom => {
            let next = match &state.overlay {
                Overlay::BrowseChannels(m) if outcome == PagedPickerOutcome::JumpBottom => {
                    state.browse_channels_rows(m).len().saturating_sub(1)
                }
                _ => 0,
            };
            if let Overlay::BrowseChannels(modal) = &mut state.overlay {
                modal.selected = next;
            }
            Vec::new()
        }
        PagedPickerOutcome::QueryChanged => handle_browse_query_changed(state),
        PagedPickerOutcome::Handled => Vec::new(),
    }
}

fn cycle_browse_filter(state: &mut AppState, forward: bool) -> Vec<Effect> {
    let next = match &state.overlay {
        Overlay::BrowseChannels(m) if forward => m.filter.next(),
        Overlay::BrowseChannels(m) => m.filter.prev(),
        _ => return Vec::new(),
    };
    state.keymap.reset_pending();
    set_browse_channels_filter(state, next)
}

/// Handles browse query change after typing or pasting into [`Overlay::BrowseChannels`].
pub(super) fn handle_browse_query_changed(state: &mut AppState) -> Vec<Effect> {
    if let Overlay::BrowseChannels(modal) = &mut state.overlay {
        modal.selected = 0;
        modal.error = None;
    }
    dispatch_browse_search(state, true)
}

/// Switches the active [`BrowseChannelFilter`] and triggers a fresh server query.
pub(super) fn set_browse_channels_filter(
    state: &mut AppState,
    filter: BrowseChannelFilter,
) -> Vec<Effect> {
    let is_same = matches!(&state.overlay, Overlay::BrowseChannels(m) if m.filter == filter);
    if is_same {
        return Vec::new();
    }
    if let Overlay::BrowseChannels(modal) = &mut state.overlay {
        modal.filter = filter;
        modal.selected = 0;
        modal.error = None;
    }
    dispatch_browse_search(state, false)
}

/// Toggles `hide_joined` locally and clamps selection to the newly filtered rows.
pub(super) fn toggle_browse_channels_hide_joined(state: &mut AppState) {
    if let Overlay::BrowseChannels(modal) = &mut state.overlay {
        modal.hide_joined = !modal.hide_joined;
    } else {
        return;
    }
    let count = match &state.overlay {
        Overlay::BrowseChannels(modal) => state.browse_channels_rows(modal).len(),
        _ => return,
    };
    if let Overlay::BrowseChannels(modal) = &mut state.overlay {
        crate::state::clamp_list_index(&mut modal.selected, count);
    }
}

fn dispatch_browse_search(state: &mut AppState, debounced: bool) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    let search_gen = state.next_browse_channels_gen();
    let (filter, query) = {
        let Overlay::BrowseChannels(modal) = &mut state.overlay else {
            return Vec::new();
        };
        modal.search_gen = search_gen;
        modal.loading = true;
        (modal.filter, modal.query.clone())
    };
    vec![Effect::Query(QueryEffect::BrowseChannels(
        BrowseChannelsParams {
            generation: state.workspace_generation,
            search_gen,
            subdomain,
            team_id,
            filter,
            query,
            debounced,
        },
    ))]
}

/// Moves the highlighted row inside [`Overlay::BrowseChannels`] by `delta` with wrap-around.
pub(super) fn move_browse_channels_selection(state: &mut AppState, delta: isize) {
    let (count, selected) = match &state.overlay {
        Overlay::BrowseChannels(modal) if !modal.loading && modal.error.is_none() => {
            (state.browse_channels_rows(modal).len(), modal.selected)
        }
        _ => return,
    };
    if let (Overlay::BrowseChannels(modal), Some(idx)) =
        (&mut state.overlay, wrap_index(selected, delta, count))
    {
        modal.selected = idx;
    }
}

enum BrowseSelectionOutcome {
    OpenJoined(Uuid),
    PreviewPublic(Box<Channel>),
    RestoreArchived { id: Uuid, name: String },
    PrivateInviteNotice,
}

fn resolve_browse_selection(state: &AppState) -> Option<BrowseSelectionOutcome> {
    let Overlay::BrowseChannels(modal) = &state.overlay else {
        return None;
    };
    if modal.loading || modal.error.is_some() {
        return None;
    }
    let rows = state.browse_channels_rows(modal);
    let idx = modal.selected.min(rows.len().saturating_sub(1));
    rows.get(idx).map(|row| {
        if row.channel.is_archived() {
            BrowseSelectionOutcome::RestoreArchived {
                id: row.channel.id,
                name: channel_display_name(row.channel).to_owned(),
            }
        } else if row.joined {
            BrowseSelectionOutcome::OpenJoined(row.channel.id)
        } else if row.channel.kind == ChannelType::Public {
            BrowseSelectionOutcome::PreviewPublic(Box::new(row.channel.clone()))
        } else {
            BrowseSelectionOutcome::PrivateInviteNotice
        }
    })
}

/// Confirms the highlighted row in [`Overlay::BrowseChannels`].
pub(super) fn confirm_browse_channels_selection(state: &mut AppState) -> Vec<Effect> {
    let Some(outcome) = resolve_browse_selection(state) else {
        return Vec::new();
    };
    match outcome {
        BrowseSelectionOutcome::OpenJoined(channel_id) => {
            state.take_overlay();
            state.focus = FocusPane::Composer;
            state.sync_composer_focus();
            let mut effects = vec![Effect::Query(QueryEffect::CancelBrowseChannels)];
            effects.extend(open_channel_by_id(state, channel_id));
            effects
        }
        BrowseSelectionOutcome::PreviewPublic(channel) => {
            state.take_overlay();
            let mut effects = vec![Effect::Query(QueryEffect::CancelBrowseChannels)];
            effects.extend(enter_channel_preview(state, *channel));
            effects
        }
        BrowseSelectionOutcome::RestoreArchived { id, name } => {
            let Some(server) = state.active_server() else {
                return Vec::new();
            };
            let subdomain = server.name.clone();
            state.take_overlay();
            vec![
                Effect::Query(QueryEffect::CancelBrowseChannels),
                Effect::Session(SessionEffect::RestoreChannel {
                    generation: state.workspace_generation,
                    subdomain,
                    channel_id: id,
                    channel_name: name,
                }),
            ]
        }
        BrowseSelectionOutcome::PrivateInviteNotice => {
            state.set_info(t!("browse.private_invite_required").into_owned());
            Vec::new()
        }
    }
}
