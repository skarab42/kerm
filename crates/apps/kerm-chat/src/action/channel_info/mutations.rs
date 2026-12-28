//! Add Member sub-mode, role toggle, remove member, and pending guest cancel handlers.

use kerm_chat_api::models::user::CurrentUser;
use kerm_chat_core::channel_info::{
    can_cancel_pending_guest, can_remove_channel_member, can_toggle_member_admin,
};
use kerm_tui::{
    CommonNavAction, DispatchOutcome, ListPickerAction,
    event::{KeyCode, KeyEvent},
    handle_filterable_picker_key,
};
use uuid::Uuid;

use super::{
    ChannelInfoEffect, ChannelInfoTarget, dispatch_add_member_search,
    members::{
        SelectedMemberTarget, execute_add_member_candidate, move_channel_info_selection,
        selected_member_row_action,
    },
};
use crate::{
    action::Effect,
    state::{
        ADD_MEMBER_DEBOUNCE_TICKS, AddMemberPickerState, AppState, ChannelInfoConfirm, Overlay,
    },
};

fn guard_member_mutation_preview(state: &mut AppState, channel_id: Uuid) -> bool {
    state.is_unjoined_preview_channel(channel_id)
        && crate::action::channel_preview::guard_preview_mutation(state)
}

pub(super) fn open_add_member_mode(state: &mut AppState) -> Vec<Effect> {
    let channel_id = match &state.overlay {
        Overlay::ChannelInfo(modal) if !modal.mutating => modal.channel_id,
        _ => return Vec::new(),
    };
    if guard_member_mutation_preview(state, channel_id)
        || !state.can_manage_channel_members(channel_id)
    {
        return Vec::new();
    }
    let request_id = state.next_channel_info_request_id();
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.filter_focused = false;
        modal.add_member = Some(AddMemberPickerState::open(request_id));
    }
    dispatch_add_member_search(state, channel_id, request_id, String::new())
}

pub(super) fn handle_add_member_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Escape {
        if let Overlay::ChannelInfo(modal) = &mut state.overlay {
            modal.add_member = None;
        }
        return Vec::new();
    }
    let action = {
        let Overlay::ChannelInfo(modal) = &mut state.overlay else {
            return Vec::new();
        };
        let Some(add) = &mut modal.add_member else {
            return Vec::new();
        };
        handle_filterable_picker_key(&mut state.keymap.common, &mut add.query, key)
    };
    match action {
        ListPickerAction::Cancel => {
            if let Overlay::ChannelInfo(modal) = &mut state.overlay {
                modal.add_member = None;
            }
            Vec::new()
        }
        ListPickerAction::QueryChanged => {
            schedule_add_member_debounce(state);
            Vec::new()
        }
        ListPickerAction::Move(delta) => move_channel_info_selection(state, delta),
        ListPickerAction::Confirm => {
            let selected = match &state.overlay {
                Overlay::ChannelInfo(modal) => {
                    modal.add_member.as_ref().map_or(0, |add| add.selected)
                }
                _ => return Vec::new(),
            };
            execute_add_member_candidate(state, selected)
        }
        ListPickerAction::Unhandled => Vec::new(),
    }
}

pub(super) fn schedule_add_member_debounce(state: &mut AppState) {
    let request_id = state.next_channel_info_request_id();
    if let Overlay::ChannelInfo(modal) = &mut state.overlay
        && let Some(add) = &mut modal.add_member
    {
        add.request_id = request_id;
        add.selected = 0;
        add.debounce_ticks = ADD_MEMBER_DEBOUNCE_TICKS;
    }
}

fn active_mutation_context(
    state: &AppState,
) -> Option<(Uuid, kerm_chat_api::models::channel::ChannelType, bool)> {
    let Overlay::ChannelInfo(modal) = &state.overlay else {
        return None;
    };
    if modal.mutating {
        return None;
    }
    let channel_id = modal.channel_id;
    let viewer_is_guest = state.me.as_ref().is_some_and(CurrentUser::is_guest);
    Some((channel_id, state.channel_kind(channel_id), viewer_is_guest))
}

pub(super) fn trigger_toggle_selected_admin(state: &mut AppState) -> Vec<Effect> {
    let Some((channel_id, channel_kind, viewer_is_guest)) = active_mutation_context(state) else {
        return Vec::new();
    };
    if guard_member_mutation_preview(state, channel_id) {
        return Vec::new();
    }
    let (Some(subdomain), Some(SelectedMemberTarget::Member(entry))) = (
        state.active_server().map(|s| s.name.clone()),
        selected_member_row_action(state),
    ) else {
        return Vec::new();
    };
    if !can_toggle_member_admin(channel_kind, viewer_is_guest, &entry) {
        return Vec::new();
    }
    let next_admin = !entry.is_admin();
    let label = entry.display_label();
    let user_id = entry.user_id();
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.mutating = true;
    }
    vec![Effect::ChannelInfo(
        ChannelInfoEffect::SetChannelMemberAdmin {
            target: ChannelInfoTarget {
                generation: state.workspace_generation,
                subdomain,
                channel_id,
            },
            user_id,
            is_admin: next_admin,
            label,
        },
    )]
}

pub(super) fn trigger_remove_or_cancel_selected(state: &mut AppState) -> Vec<Effect> {
    let Some((channel_id, channel_kind, viewer_is_guest)) = active_mutation_context(state) else {
        return Vec::new();
    };
    if guard_member_mutation_preview(state, channel_id) {
        return Vec::new();
    }
    let viewer_id = state.me.as_ref().map_or(Uuid::nil(), |m| m.id);
    let confirm = match selected_member_row_action(state) {
        Some(SelectedMemberTarget::Member(entry))
            if can_remove_channel_member(channel_kind, viewer_is_guest, viewer_id, &entry) =>
        {
            ChannelInfoConfirm::RemoveMember {
                user_id: entry.user_id(),
                label: entry.display_label(),
            }
        }
        Some(SelectedMemberTarget::PendingGuest(invite))
            if can_cancel_pending_guest(channel_kind, viewer_is_guest) =>
        {
            ChannelInfoConfirm::CancelPendingGuest {
                invite_id: invite.id,
                email: invite.email,
            }
        }
        _ => return Vec::new(),
    };
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.pending_confirm = Some(confirm);
    }
    Vec::new()
}

pub(super) fn handle_confirm_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match key.code {
        KeyCode::Char('y' | 'Y') | KeyCode::Enter => return confirm_channel_info_pending(state),
        KeyCode::Char('n' | 'N') | KeyCode::Escape => {
            if let Overlay::ChannelInfo(modal) = &mut state.overlay {
                modal.pending_confirm = None;
            }
            return Vec::new();
        }
        _ => {}
    }
    if matches!(
        state.keymap.common.nav.dispatch(key),
        DispatchOutcome::Matched(CommonNavAction::Cancel)
    ) && let Overlay::ChannelInfo(modal) = &mut state.overlay
    {
        modal.pending_confirm = None;
    }
    Vec::new()
}

/// Executes the active inline confirmation inside [`Overlay::ChannelInfo`].
fn confirm_channel_info_pending(state: &mut AppState) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let Overlay::ChannelInfo(modal) = &mut state.overlay else {
        return Vec::new();
    };
    let Some(confirm) = modal.pending_confirm.take() else {
        return Vec::new();
    };
    modal.mutating = true;
    let target = ChannelInfoTarget {
        generation: state.workspace_generation,
        subdomain,
        channel_id: modal.channel_id,
    };
    match confirm {
        ChannelInfoConfirm::RemoveMember { user_id, label } => {
            vec![Effect::ChannelInfo(
                ChannelInfoEffect::RemoveChannelMember {
                    target,
                    user_id,
                    label,
                },
            )]
        }
        ChannelInfoConfirm::CancelPendingGuest { invite_id, email } => {
            vec![Effect::ChannelInfo(
                ChannelInfoEffect::CancelPendingGuestInvite {
                    target,
                    invite_id,
                    email,
                },
            )]
        }
    }
}
