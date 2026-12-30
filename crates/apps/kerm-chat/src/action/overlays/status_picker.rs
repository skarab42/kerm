//! Keyboard and selection handlers for `Overlay::StatusPicker`.

use kerm_chat_api::models::user::PresenceState;
use kerm_tui::{
    ChordEventExt, CommonGlobalAction, CommonNavAction, DispatchOutcome, LayerMatch,
    event::KeyEvent, wrap_index,
};

use crate::{
    action::{
        Effect,
        status_cmd::{emit_clear_custom_status, emit_status_update},
    },
    keymap::ChatModalAction,
    state::{AppState, Overlay},
};

enum StatusKey {
    Modal(ChatModalAction),
    Nav(CommonNavAction),
}

pub(super) fn handle_status_picker_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    if let Some(handled) = handle_status_global(state, common_outcome) {
        return handled;
    }
    match dispatch_status_layers(state, key) {
        DispatchOutcome::Matched(StatusKey::Modal(ChatModalAction::ClearCustomStatus)) => {
            state.dismiss_overlay();
            emit_clear_custom_status(state)
        }
        DispatchOutcome::Matched(StatusKey::Nav(CommonNavAction::Cancel)) => {
            state.dismiss_overlay();
            Vec::new()
        }
        DispatchOutcome::Matched(StatusKey::Nav(CommonNavAction::Confirm)) => {
            confirm_status_picker(state)
        }
        DispatchOutcome::Matched(StatusKey::Nav(CommonNavAction::MoveDown)) => {
            move_status_picker(state, 1);
            Vec::new()
        }
        DispatchOutcome::Matched(StatusKey::Nav(CommonNavAction::MoveUp)) => {
            move_status_picker(state, -1);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn handle_status_global(
    state: &mut AppState,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Option<Vec<Effect>> {
    match common_outcome {
        DispatchOutcome::Pending(_) | DispatchOutcome::Aborted => Some(Vec::new()),
        DispatchOutcome::Matched(CommonGlobalAction::FocusNext) => {
            move_status_picker(state, 1);
            Some(Vec::new())
        }
        DispatchOutcome::Matched(CommonGlobalAction::FocusPrev) => {
            move_status_picker(state, -1);
            Some(Vec::new())
        }
        DispatchOutcome::Matched(CommonGlobalAction::Dismiss) => {
            state.dismiss_overlay();
            Some(Vec::new())
        }
        DispatchOutcome::Unmatched | DispatchOutcome::Matched(_) => None,
    }
}

fn dispatch_status_layers(state: &mut AppState, key: KeyEvent) -> DispatchOutcome<StatusKey> {
    let has_custom = state.my_custom_status.is_some();
    state.keymap.common.chord.dispatch_key_layers(key, |seq| {
        let modal = if has_custom {
            state
                .keymap
                .modals
                .probe_filtered(seq, |a| matches!(a, ChatModalAction::ClearCustomStatus))
                .map(StatusKey::Modal)
        } else {
            LayerMatch::None
        };
        modal.or_else(|| state.keymap.common.nav.probe(seq).map(StatusKey::Nav))
    })
}

pub(in crate::action) fn move_status_picker(state: &mut AppState, delta: isize) {
    if let Overlay::StatusPicker(picker) = &mut state.overlay
        && let Some(idx) = wrap_index(picker.selected, delta, PresenceState::STANDARD.len())
    {
        picker.selected = idx;
    }
}

pub(in crate::action) fn confirm_status_picker(state: &mut AppState) -> Vec<Effect> {
    let Overlay::StatusPicker(picker) = state.take_overlay() else {
        return Vec::new();
    };
    let Some(status) = PresenceState::STANDARD.get(picker.selected).cloned() else {
        return Vec::new();
    };
    emit_status_update(state, status)
}
