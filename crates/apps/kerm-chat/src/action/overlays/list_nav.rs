//! Shared navigation key dispatch for non-filterable list modals (`/reminders`, `/pins`).

use kerm_tui::{
    CommonGlobalAction, CommonModalAction, CommonNavAction, DispatchOutcome, event::KeyEvent,
};

use super::PickerConfirmFn;
use crate::{
    action::{Effect, ack::move_ack_details_selection},
    state::{AppState, Overlay},
};

/// Page step for `PageUp` / `PageDown` inside non-filterable list modals.
const LIST_MODAL_PAGE_STEP: isize = 8;

/// Common navigation outcome for non-filterable list modals (`/reminders`, `/pins`, `AckDetails`,
/// `SidebarActions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListModalNav {
    Dismiss,
    Move(isize),
    First,
    Last,
    Confirm,
    Pending,
    Unhandled,
}

/// Maps `[common.nav]` bindings into a [`ListModalNav`].
fn dispatch_list_modal_nav(common: &mut kerm_tui::CommonKeymap, key: KeyEvent) -> ListModalNav {
    match common.chord.dispatch_one(&common.nav, key) {
        DispatchOutcome::Matched(CommonNavAction::MoveUp) => ListModalNav::Move(-1),
        DispatchOutcome::Matched(CommonNavAction::MoveDown) => ListModalNav::Move(1),
        DispatchOutcome::Matched(CommonNavAction::PageUp) => {
            ListModalNav::Move(-LIST_MODAL_PAGE_STEP)
        }
        DispatchOutcome::Matched(CommonNavAction::PageDown) => {
            ListModalNav::Move(LIST_MODAL_PAGE_STEP)
        }
        DispatchOutcome::Matched(CommonNavAction::HalfPageUp) => {
            ListModalNav::Move(-(LIST_MODAL_PAGE_STEP / 2))
        }
        DispatchOutcome::Matched(CommonNavAction::HalfPageDown) => {
            ListModalNav::Move(LIST_MODAL_PAGE_STEP / 2)
        }
        DispatchOutcome::Matched(CommonNavAction::JumpTop) => ListModalNav::First,
        DispatchOutcome::Matched(CommonNavAction::JumpBottom) => ListModalNav::Last,
        DispatchOutcome::Matched(CommonNavAction::Confirm) => ListModalNav::Confirm,
        DispatchOutcome::Matched(CommonNavAction::Cancel) => ListModalNav::Dismiss,
        DispatchOutcome::Pending(_) | DispatchOutcome::Aborted => ListModalNav::Pending,
        DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => ListModalNav::Unhandled,
    }
}

/// Applies `[common.nav]` dispatch for non-filterable list modals (`PinnedPosts`,
/// `RemindersModal`, `SidebarActions`, `AckDetails`), returning `Some(effects)` when handled
/// (including pending/aborted multi-key chords) or `None` when `key` was unmatched and may fall
/// through to local shortcuts.
pub(in crate::action) fn try_apply_list_modal_nav(
    state: &mut AppState,
    key: KeyEvent,
    on_confirm: PickerConfirmFn,
) -> Option<Vec<Effect>> {
    match dispatch_list_modal_nav(&mut state.keymap.common, key) {
        ListModalNav::Dismiss => {
            state.dismiss_overlay();
            Some(Vec::new())
        }
        ListModalNav::Move(delta) => {
            apply_list_modal_move(state, delta);
            Some(Vec::new())
        }
        ListModalNav::First => {
            apply_list_modal_boundary(state, true);
            Some(Vec::new())
        }
        ListModalNav::Last => {
            apply_list_modal_boundary(state, false);
            Some(Vec::new())
        }
        ListModalNav::Confirm => Some(on_confirm(state)),
        ListModalNav::Pending => Some(Vec::new()),
        ListModalNav::Unhandled => None,
    }
}

fn apply_list_modal_move(state: &mut AppState, delta: isize) {
    match &mut state.overlay {
        Overlay::PinnedPosts(modal) if !modal.loading => modal.move_selection(delta),
        Overlay::RemindersModal(modal) if !modal.loading => modal.move_selection(delta),
        Overlay::SidebarActions(modal) => modal.move_by(delta),
        Overlay::AckDetails(_) => move_ack_details_selection(state, delta),
        _ => {}
    }
}

fn apply_list_modal_boundary(state: &mut AppState, first: bool) {
    match &mut state.overlay {
        Overlay::PinnedPosts(modal) if first => modal.select_first(),
        Overlay::PinnedPosts(modal) => modal.select_last(),
        Overlay::RemindersModal(modal) if first => modal.select_first(),
        Overlay::RemindersModal(modal) => modal.select_last(),
        Overlay::SidebarActions(modal) => modal.jump_edge(first),
        Overlay::AckDetails(modal) => {
            let post_id = modal.post_id;
            let next = if first {
                0
            } else {
                state
                    .sorted_acknowledgements_for_post(post_id)
                    .len()
                    .saturating_sub(1)
            };
            if let Overlay::AckDetails(m) = &mut state.overlay {
                m.selected = next;
            }
        }
        _ => {}
    }
}

/// Outcome of dispatching non-printable `[common.nav]` keys inside a text-input form modal
/// (`CategoryInput`, `CreateChannel`, `ChannelEdit`, `ConvertGm`, `RemindPicker`, `ScheduleModal`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::action) enum TextInputModalNav {
    Confirm,
    Cancel,
    MoveUp,
    Pending,
    NotMatched,
}

/// Dispatches `[common.nav]` `Confirm`, `Cancel`, and `MoveUp` for text-input form modals while
/// letting bare printable characters type into the active input field (unless a multi-key chord is
/// pending).
pub(in crate::action) fn dispatch_text_input_modal_nav(
    common: &mut kerm_tui::CommonKeymap,
    key: KeyEvent,
) -> TextInputModalNav {
    if !common.chord.is_pending() && kerm_tui::is_bare_printable_char(key) {
        return TextInputModalNav::NotMatched;
    }
    match common.chord.dispatch_one(&common.nav, key) {
        DispatchOutcome::Matched(CommonNavAction::Confirm) => TextInputModalNav::Confirm,
        DispatchOutcome::Matched(CommonNavAction::Cancel) => TextInputModalNav::Cancel,
        DispatchOutcome::Matched(CommonNavAction::MoveUp) => TextInputModalNav::MoveUp,
        DispatchOutcome::Pending(_) | DispatchOutcome::Aborted => TextInputModalNav::Pending,
        DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => TextInputModalNav::NotMatched,
    }
}

/// Dispatches standard `Enter`/`y`/`Y` (confirm) and `Esc`/`q`/`n`/`N` (cancel) confirmation keys,
/// dismissing the active overlay on cancel.
pub(in crate::action) fn dispatch_yes_no_confirm(
    state: &mut AppState,
    key: KeyEvent,
    on_confirm: PickerConfirmFn,
) -> Vec<Effect> {
    dispatch_yes_no_confirm_with_cancel(state, key, on_confirm, AppState::dismiss_overlay)
}

/// Dispatches `[common.nav]` `Confirm`/`Cancel` and `[common.modal]` `ConfirmYes`/`ConfirmNo`
/// keys with a custom `on_cancel` handler (used by overlays with inline confirmation layers).
pub(in crate::action) fn dispatch_yes_no_confirm_with_cancel(
    state: &mut AppState,
    key: KeyEvent,
    on_confirm: PickerConfirmFn,
    on_cancel: fn(&mut AppState),
) -> Vec<Effect> {
    match state.keymap.common.chord.dispatch_pair_filtered(
        &state.keymap.common.nav,
        |a| matches!(a, CommonNavAction::Confirm | CommonNavAction::Cancel),
        &state.keymap.common.modal,
        key,
    ) {
        DispatchOutcome::Matched(
            kerm_tui::TwoLayerAction::First(CommonNavAction::Confirm)
            | kerm_tui::TwoLayerAction::Second(CommonModalAction::ConfirmYes),
        ) => on_confirm(state),
        DispatchOutcome::Matched(
            kerm_tui::TwoLayerAction::First(CommonNavAction::Cancel)
            | kerm_tui::TwoLayerAction::Second(CommonModalAction::ConfirmNo),
        ) => {
            on_cancel(state);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

/// Handles `submitting` gating, `[common.global]` `FocusNext`/`FocusPrev` focus toggling, and
/// focus dispatch for two-pane modals (`ForwardPost`, `RemindPicker`, `ScheduleModal`).
pub(in crate::action) fn dispatch_two_pane_modal_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    let is_tab = matches!(
        common_outcome,
        DispatchOutcome::Matched(CommonGlobalAction::FocusNext | CommonGlobalAction::FocusPrev)
    );
    let theme = state.theme;
    let handler: fn(&mut AppState, KeyEvent) -> Vec<Effect> = match &mut state.overlay {
        Overlay::ForwardPost(m) if m.submitting => return Vec::new(),
        Overlay::ForwardPost(m) => {
            if is_tab {
                m.toggle_focus(&theme);
                state.keymap.reset_pending();
                return Vec::new();
            }
            if m.focus == crate::state::ForwardModalFocus::Target {
                crate::action::forward_modal::handle_forward_target_key
            } else {
                crate::action::forward_modal::handle_forward_comment_key
            }
        }
        Overlay::RemindPicker(m) if m.submitting => return Vec::new(),
        Overlay::RemindPicker(m) => {
            if is_tab {
                m.toggle_focus(&theme);
                state.keymap.reset_pending();
                return Vec::new();
            }
            if m.focus == crate::state::RemindPickerFocus::Presets {
                crate::action::remind_picker::handle_remind_presets_key
            } else {
                crate::action::remind_picker::handle_remind_custom_input_key
            }
        }
        Overlay::ScheduleModal(m) => {
            if is_tab {
                m.toggle_focus();
                state.keymap.reset_pending();
                return Vec::new();
            }
            if m.focus == crate::state::ScheduleModalFocus::Presets {
                crate::action::schedule_modal::handle_schedule_presets_key
            } else {
                crate::action::schedule_modal::handle_schedule_custom_input_key
            }
        }
        _ => return Vec::new(),
    };
    handler(state, key)
}
