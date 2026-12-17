//! Shared simple-list picker dispatch and multi-item post picker handlers (`o`, `s`, `g`).

use crossterm::event::KeyEvent;
use kerm_tui::{CommonGlobalAction, DispatchOutcome, ListPickerAction, handle_list_picker_key};

use super::{
    Effect,
    jump::jump_to_permalink_target,
    media::{emit_download_attachment, emit_open_url},
    overlays::{PickerConfirmFn, PickerMoveFn},
};
use crate::state::{AppState, Overlay, PostItemAction, PostPickerItem};

/// Dispatches a non-filterable list picker (`WorkspacePicker`, `StatusPicker`, `PostItemsPicker`).
pub(super) fn dispatch_simple_list_picker(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
    confirm: PickerConfirmFn,
    move_sel: PickerMoveFn,
) -> Vec<Effect> {
    match handle_list_picker_key(&mut state.keymap.common.nav, common_outcome, key) {
        ListPickerAction::Cancel => {
            state.dismiss_overlay();
            Vec::new()
        }
        ListPickerAction::Confirm => confirm(state),
        ListPickerAction::Move(delta) => {
            move_sel(state, delta);
            Vec::new()
        }
        ListPickerAction::QueryChanged | ListPickerAction::Unhandled => Vec::new(),
    }
}

/// Moves the highlighted row in [`Overlay::PostItemsPicker`] with wrap-around.
pub(super) fn move_post_items_picker(state: &mut AppState, delta: isize) {
    if let Overlay::PostItemsPicker(picker) = &mut state.overlay {
        picker.move_by(delta);
    }
}

/// Closes [`Overlay::PostItemsPicker`] and dispatches the action for the highlighted item.
pub(super) fn confirm_post_items_picker(state: &mut AppState) -> Vec<Effect> {
    let Overlay::PostItemsPicker(picker) = state.take_overlay() else {
        return Vec::new();
    };
    let Some(item) = picker.items.get(picker.selected) else {
        return Vec::new();
    };
    match (picker.action, item) {
        (PostItemAction::Open, PostPickerItem::File(file)) => {
            emit_download_attachment(state, file.id.clone(), file.name.clone(), true)
        }
        (PostItemAction::Open, PostPickerItem::Link { url, .. }) => {
            emit_open_url(state, url.clone())
        }
        (PostItemAction::Save, PostPickerItem::File(file)) => {
            emit_download_attachment(state, file.id.clone(), file.name.clone(), false)
        }
        (PostItemAction::JumpPermalink, PostPickerItem::Permalink(target)) => {
            jump_to_permalink_target(state, target)
        }
        _ => Vec::new(),
    }
}
