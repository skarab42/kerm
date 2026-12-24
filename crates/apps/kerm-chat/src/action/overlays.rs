//! Keyboard handlers for modal overlays (Help, Delete Confirm, Workspace/Status/Theme pickers).

use crossterm::event::KeyEvent;
use kerm_chat_api::models::user::PresenceState;
use kerm_tui::{
    CommonGlobalAction, CommonModalAction, CommonNavAction, DispatchOutcome, ListPickerAction,
    wrap_index,
};

use super::{
    Effect, PostEffect,
    broadcast_confirm::handle_broadcast_confirm_key,
    category_crud::{handle_category_delete_confirm_key, handle_category_input_key},
    category_manage::{confirm_move_channel_picker, move_channel_picker},
    channel_notify::handle_channel_notify_key,
    dm::handle_dm_picker_key,
    mark_all_read::handle_mark_all_read_confirm_key,
    media::handle_media_preview_key,
    notify::handle_notify_settings_key,
    pinned_modal::handle_pinned_modal_key,
    post_items_picker::{
        confirm_post_items_picker, dispatch_simple_list_picker, move_post_items_picker,
    },
    preset_pickers::{handle_keymap_picker_key, handle_theme_picker_key},
    reactions::{confirm_reaction_picker, move_reaction_picker},
    remind_picker::handle_remind_picker_key,
    reminders_modal::handle_reminders_modal_key,
    schedule_modal::handle_schedule_modal_key,
    search::handle_search_modal_key,
    status_cmd::{emit_clear_custom_status, emit_status_update},
    update::{handle_update_modal_key, handle_whats_new_modal_key},
    workspace::switch_to_workspace,
};
pub(super) use super::{
    preset_pickers::{confirm_preset_picker, move_keymap_picker, move_theme_picker},
    switcher::{confirm_switcher_selection, move_switcher_selection},
};
use crate::{
    keymap::ChatModalAction,
    state::{AppState, Overlay},
};

pub(super) type PickerConfirmFn = fn(&mut AppState) -> Vec<Effect>;
pub(super) type PickerMoveFn = fn(&mut AppState, isize);

/// Common navigation outcome for non-filterable list modals (`/reminders`, `/pins`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ListModalNav {
    Dismiss,
    Move(isize),
    First,
    Last,
    Confirm,
    Unhandled,
}

/// Maps standard list-modal navigation keys (`Esc`/`q`, `↑`/`↓`/`j`/`k`/`Ctrl+P`/`Ctrl+N`,
/// `Home`/`End`/`G`, `Enter`, and `[common.nav]` bindings) into a [`ListModalNav`].
pub(super) fn dispatch_list_modal_nav(
    nav: &mut kerm_tui::Keymap<CommonNavAction>,
    key: KeyEvent,
) -> ListModalNav {
    use crossterm::event::{KeyCode, KeyModifiers};
    match (key.code, key.modifiers) {
        (KeyCode::Esc | KeyCode::Char('q'), KeyModifiers::NONE) => ListModalNav::Dismiss,
        (KeyCode::Char('p'), KeyModifiers::CONTROL)
        | (KeyCode::Up | KeyCode::Char('k'), KeyModifiers::NONE) => ListModalNav::Move(-1),
        (KeyCode::Char('n'), KeyModifiers::CONTROL)
        | (KeyCode::Down | KeyCode::Char('j'), KeyModifiers::NONE) => ListModalNav::Move(1),
        (KeyCode::Home, KeyModifiers::NONE) => ListModalNav::First,
        (KeyCode::End, KeyModifiers::NONE)
        | (KeyCode::Char('G'), KeyModifiers::NONE | KeyModifiers::SHIFT) => ListModalNav::Last,
        (KeyCode::Enter, KeyModifiers::NONE) => ListModalNav::Confirm,
        _ => match nav.dispatch(key) {
            DispatchOutcome::Matched(CommonNavAction::MoveUp) => ListModalNav::Move(-1),
            DispatchOutcome::Matched(CommonNavAction::MoveDown) => ListModalNav::Move(1),
            DispatchOutcome::Matched(CommonNavAction::JumpTop) => ListModalNav::First,
            DispatchOutcome::Matched(CommonNavAction::JumpBottom) => ListModalNav::Last,
            DispatchOutcome::Matched(CommonNavAction::Confirm) => ListModalNav::Confirm,
            DispatchOutcome::Matched(CommonNavAction::Cancel) => ListModalNav::Dismiss,
            _ => ListModalNav::Unhandled,
        },
    }
}

/// Dispatches a filterable list picker action (`Cancel`, `Confirm`, `Move`, `QueryChanged`)
/// for modals backed by a `(query, selected)` pair.
pub(super) fn apply_filterable_picker_outcome(
    state: &mut AppState,
    action: ListPickerAction,
    confirm: PickerConfirmFn,
    move_sel: PickerMoveFn,
    on_query_changed: PickerConfirmFn,
) -> Vec<Effect> {
    match action {
        ListPickerAction::Cancel => {
            state.dismiss_overlay();
            Vec::new()
        }
        ListPickerAction::Confirm => confirm(state),
        ListPickerAction::Move(delta) => {
            move_sel(state, delta);
            Vec::new()
        }
        ListPickerAction::QueryChanged => on_query_changed(state),
        ListPickerAction::Unhandled => Vec::new(),
    }
}

/// Dispatches keyboard input for a filterable modal (`QuickSwitcher` / `ReactionPicker`) whose
/// query change simply resets `selected = 0`.
fn handle_simple_filterable_picker_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let (query, selected, confirm, move_sel): (_, _, PickerConfirmFn, PickerMoveFn) =
        match &mut state.overlay {
            Overlay::QuickSwitcher(sw) => (
                &mut sw.query,
                &mut sw.selected,
                confirm_switcher_selection,
                move_switcher_selection,
            ),
            Overlay::ReactionPicker(rp) => (
                &mut rp.query,
                &mut rp.selected,
                confirm_reaction_picker,
                move_reaction_picker,
            ),
            _ => return Vec::new(),
        };
    let action = kerm_tui::handle_filterable_picker_key(&mut state.keymap.common, query, key);
    if action == ListPickerAction::QueryChanged {
        *selected = 0;
        return Vec::new();
    }
    apply_filterable_picker_outcome(state, action, confirm, move_sel, |_| Vec::new())
}

pub(super) fn handle_overlay_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    if handle_overlay_global_dismiss(state, common_outcome) {
        return Vec::new();
    }
    match state.overlay {
        Overlay::Help => handle_help_modal_key(state, key),
        Overlay::QuickSwitcher(_) | Overlay::ReactionPicker(_) => {
            handle_simple_filterable_picker_key(state, key)
        }
        Overlay::ThemePicker(_) => handle_theme_picker_key(state, key, common_outcome),
        Overlay::KeymapPicker(_) => handle_keymap_picker_key(state, key, common_outcome),
        Overlay::StatusPicker(_) => handle_status_picker_key(state, key, common_outcome),
        Overlay::WorkspacePicker(_) => dispatch_simple_list_picker(
            state,
            key,
            common_outcome,
            confirm_workspace_picker,
            move_workspace_picker,
        ),
        Overlay::DeleteConfirm(_) => handle_delete_confirm_key(state, key),
        Overlay::MarkAllReadConfirm(_) => handle_mark_all_read_confirm_key(state, key),
        Overlay::BroadcastConfirm(_) => handle_broadcast_confirm_key(state, key),
        Overlay::MediaPreview(_) => handle_media_preview_key(state, key),
        Overlay::PostItemsPicker(_) => dispatch_simple_list_picker(
            state,
            key,
            common_outcome,
            confirm_post_items_picker,
            move_post_items_picker,
        ),
        Overlay::Search(_) => handle_search_modal_key(state, key, common_outcome),
        Overlay::NotifySettings(_) => handle_notify_settings_key(state, key),
        Overlay::ChannelNotify(_) => handle_channel_notify_key(state, key),
        Overlay::MoveChannel(_) => dispatch_simple_list_picker(
            state,
            key,
            common_outcome,
            confirm_move_channel_picker,
            move_channel_picker,
        ),
        Overlay::CategoryInput(_) => handle_category_input_key(state, key),
        Overlay::CategoryDeleteConfirm(_) => handle_category_delete_confirm_key(state, key),
        Overlay::DmPicker(_) => handle_dm_picker_key(state, key),
        Overlay::ScheduleModal(_) => handle_schedule_modal_key(state, key),
        Overlay::RemindPicker(_) => handle_remind_picker_key(state, key),
        Overlay::RemindersModal(_) => handle_reminders_modal_key(state, key),
        Overlay::PinnedPosts(_) => handle_pinned_modal_key(state, key),
        Overlay::Update(_) => handle_update_modal_key(state, key, common_outcome),
        Overlay::WhatsNew(_) => handle_whats_new_modal_key(state, key, common_outcome),
        Overlay::None => Vec::new(),
    }
}

fn handle_overlay_global_dismiss(
    state: &mut AppState,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> bool {
    match common_outcome {
        DispatchOutcome::Pending(_) => true,
        DispatchOutcome::Matched(CommonGlobalAction::Dismiss) => {
            if state.keymap.pending_prefix().is_some() {
                state.keymap.reset_pending();
            } else {
                state.dismiss_overlay();
            }
            true
        }
        DispatchOutcome::Unmatched | DispatchOutcome::Matched(_) => false,
    }
}

fn handle_help_modal_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if let Some(should_close) = state.keymap.dispatch_help_toggle(key) {
        if should_close {
            state.dismiss_overlay();
        }
        return Vec::new();
    }
    let max_scroll = state.layout.get().overlay_max_scroll;
    match kerm_tui::handle_help_modal_key(
        &mut state.keymap.common.nav,
        state.help_scroll,
        max_scroll,
        key,
    ) {
        kerm_tui::HelpModalOutcome::Close => state.dismiss_overlay(),
        kerm_tui::HelpModalOutcome::Scroll(next) => state.help_scroll = next,
        kerm_tui::HelpModalOutcome::Unhandled => {}
    }
    Vec::new()
}

/// Dispatches standard `Enter`/`y`/`Y` (confirm) and `Esc`/`q`/`n`/`N` (cancel) confirmation keys.
pub(super) fn dispatch_yes_no_confirm(
    state: &mut AppState,
    key: KeyEvent,
    on_confirm: PickerConfirmFn,
) -> Vec<Effect> {
    match state.keymap.common.nav.dispatch(key) {
        DispatchOutcome::Matched(CommonNavAction::Confirm) => return on_confirm(state),
        DispatchOutcome::Matched(CommonNavAction::Cancel) => {
            state.dismiss_overlay();
            return Vec::new();
        }
        DispatchOutcome::Pending(_) => return Vec::new(),
        _ => {}
    }
    match state.keymap.common.modal.dispatch(key) {
        DispatchOutcome::Matched(CommonModalAction::ConfirmYes) => on_confirm(state),
        DispatchOutcome::Matched(CommonModalAction::ConfirmNo) => {
            state.dismiss_overlay();
            Vec::new()
        }
        DispatchOutcome::Pending(_) | DispatchOutcome::Unmatched | DispatchOutcome::Matched(_) => {
            Vec::new()
        }
    }
}

fn handle_delete_confirm_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    dispatch_yes_no_confirm(state, key, confirm_delete_post)
}

pub(super) fn confirm_delete_post(state: &mut AppState) -> Vec<Effect> {
    let Overlay::DeleteConfirm(confirm) = state.take_overlay() else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    vec![Effect::Post(PostEffect::DeletePost {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        channel_id: confirm.channel_id,
        post_id: confirm.post_id,
    })]
}

pub(super) fn move_workspace_picker(state: &mut AppState, delta: isize) {
    let len = state.servers.len();
    if let Overlay::WorkspacePicker(picker) = &mut state.overlay
        && let Some(idx) = wrap_index(picker.selected, delta, len)
    {
        picker.selected = idx;
    }
}

pub(super) fn confirm_workspace_picker(state: &mut AppState) -> Vec<Effect> {
    let Overlay::WorkspacePicker(picker) = state.take_overlay() else {
        return Vec::new();
    };
    let Some(server) = state.servers.get(picker.selected) else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let display_name = server.display_name.clone();
    switch_to_workspace(state, subdomain, &display_name)
}

fn handle_status_picker_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    if state.my_custom_status.is_some() {
        match state.keymap.modals.dispatch(key) {
            DispatchOutcome::Matched(ChatModalAction::ClearCustomStatus) => {
                state.dismiss_overlay();
                return emit_clear_custom_status(state);
            }
            DispatchOutcome::Pending(_) => return Vec::new(),
            DispatchOutcome::Unmatched | DispatchOutcome::Matched(_) => {}
        }
    }
    dispatch_simple_list_picker(
        state,
        key,
        common_outcome,
        confirm_status_picker,
        move_status_picker,
    )
}

pub(super) fn move_status_picker(state: &mut AppState, delta: isize) {
    if let Overlay::StatusPicker(picker) = &mut state.overlay
        && let Some(idx) = wrap_index(picker.selected, delta, PresenceState::STANDARD.len())
    {
        picker.selected = idx;
    }
}

pub(super) fn confirm_status_picker(state: &mut AppState) -> Vec<Effect> {
    let Overlay::StatusPicker(picker) = state.take_overlay() else {
        return Vec::new();
    };
    let Some(status) = PresenceState::STANDARD.get(picker.selected).cloned() else {
        return Vec::new();
    };
    emit_status_update(state, status)
}
