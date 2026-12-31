//! Shared simple-list picker dispatch and multi-item post picker handlers (`o`, `s`, `g`).

use kerm_tui::{CommonGlobalAction, DispatchOutcome, event::KeyEvent, handle_list_picker_key};

use super::{
    Effect, MediaEffect,
    jump::jump_to_permalink_target,
    media::{emit_download_attachment, emit_open_url},
    overlays::{PickerConfirmFn, PickerMoveFn, apply_filterable_picker_outcome},
    params::CopyKind,
    post_actions::toggle_collapsible_item,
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
    let action = handle_list_picker_key(&mut state.keymap.common, common_outcome, key);
    apply_filterable_picker_outcome(state, action, confirm, move_sel, |_| Vec::new())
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
        (PostItemAction::CopyCode, PostPickerItem::CodeBlock { content, .. }) => {
            vec![Effect::Media(MediaEffect::CopyToClipboard {
                text: content.clone(),
                kind: CopyKind::CodeBlock,
            })]
        }
        (
            PostItemAction::ToggleCollapse,
            PostPickerItem::CollapsibleMedia {
                post_id,
                in_thread,
                item,
                ..
            },
        ) => toggle_collapsible_item(state, *post_id, *in_thread, item),
        _ => Vec::new(),
    }
}
