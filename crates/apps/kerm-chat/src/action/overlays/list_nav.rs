//! Shared navigation key dispatch for non-filterable list modals (`/reminders`, `/pins`).

use kerm_tui::{CommonModalAction, CommonNavAction, DispatchOutcome, event::KeyEvent};

use super::PickerConfirmFn;
use crate::{action::Effect, state::AppState};

/// Common navigation outcome for non-filterable list modals (`/reminders`, `/pins`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListModalNav {
    Dismiss,
    Move(isize),
    First,
    Last,
    Confirm,
    Unhandled,
}

/// Maps `[common.nav]` bindings into a [`ListModalNav`].
pub(crate) fn dispatch_list_modal_nav(
    nav: &mut kerm_tui::Keymap<CommonNavAction>,
    key: KeyEvent,
) -> ListModalNav {
    match nav.dispatch(key) {
        DispatchOutcome::Matched(CommonNavAction::MoveUp) => ListModalNav::Move(-1),
        DispatchOutcome::Matched(CommonNavAction::MoveDown) => ListModalNav::Move(1),
        DispatchOutcome::Matched(CommonNavAction::JumpTop) => ListModalNav::First,
        DispatchOutcome::Matched(CommonNavAction::JumpBottom) => ListModalNav::Last,
        DispatchOutcome::Matched(CommonNavAction::Confirm) => ListModalNav::Confirm,
        DispatchOutcome::Matched(CommonNavAction::Cancel) => ListModalNav::Dismiss,
        DispatchOutcome::Pending(_) | DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => {
            ListModalNav::Unhandled
        }
    }
}

/// Outcome of dispatching non-printable `[common.nav]` confirm/cancel keys inside a text-input
/// form modal (`CategoryInput`, `CreateChannel`, `ChannelEdit`, `ConvertGm`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::action) enum TextInputModalNav {
    Confirm,
    Cancel,
    Pending,
    NotMatched,
}

/// Dispatches `[common.nav]` `Confirm` and `Cancel` for text-input form modals while letting bare
/// printable characters type into the active input field (unless a multi-key chord is pending).
pub(in crate::action) fn dispatch_text_input_modal_nav(
    nav: &mut kerm_tui::Keymap<CommonNavAction>,
    key: KeyEvent,
) -> TextInputModalNav {
    if !nav.is_pending() && kerm_tui::is_bare_printable_char(key) {
        return TextInputModalNav::NotMatched;
    }
    match nav.dispatch(key) {
        DispatchOutcome::Matched(CommonNavAction::Confirm) => TextInputModalNav::Confirm,
        DispatchOutcome::Matched(CommonNavAction::Cancel) => TextInputModalNav::Cancel,
        DispatchOutcome::Pending(_) => TextInputModalNav::Pending,
        DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => TextInputModalNav::NotMatched,
    }
}

/// Dispatches standard `Enter`/`y`/`Y` (confirm) and `Esc`/`q`/`n`/`N` (cancel) confirmation keys.
pub(in crate::action) fn dispatch_yes_no_confirm(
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

/// Handles `submitting` gating, `Tab`/`BackTab` focus toggling, and focus dispatch for two-pane
/// modals (`ForwardPost`, `RemindPicker`).
pub(in crate::action) fn dispatch_two_pane_modal_tab(
    state: &mut AppState,
    key: KeyEvent,
    on_primary: fn(&mut AppState, KeyEvent) -> Vec<Effect>,
    on_secondary: fn(&mut AppState, KeyEvent) -> Vec<Effect>,
) -> Vec<Effect> {
    let is_tab = matches!(
        key.code,
        kerm_tui::event::KeyCode::Tab | kerm_tui::event::KeyCode::BackTab
    );
    let theme = state.theme;
    let mut toggled = false;
    let in_primary = match &mut state.overlay {
        crate::state::Overlay::ForwardPost(m) => {
            if m.submitting {
                return Vec::new();
            }
            if is_tab {
                m.toggle_focus(&theme);
                toggled = true;
            }
            m.focus == crate::state::ForwardModalFocus::Target
        }
        crate::state::Overlay::RemindPicker(m) => {
            if m.submitting {
                return Vec::new();
            }
            if is_tab {
                m.toggle_focus(&theme);
                toggled = true;
            }
            m.focus == crate::state::RemindPickerFocus::Presets
        }
        _ => return Vec::new(),
    };
    if toggled {
        state.keymap.reset_pending();
        return Vec::new();
    }
    if in_primary {
        on_primary(state, key)
    } else {
        on_secondary(state, key)
    }
}

/// Wraps the active `ForwardPost` or `MoveThread` modal's target selection by `delta` within `0..len`.
pub(in crate::action) fn step_picker_selection(state: &mut AppState, delta: isize, len: usize) {
    let (selected, error, submitting) = match &mut state.overlay {
        crate::state::Overlay::ForwardPost(m) => (&mut m.selected, &mut m.error, m.submitting),
        crate::state::Overlay::MoveThread(m) => (&mut m.selected, &mut m.error, m.submitting),
        _ => return,
    };
    if !submitting
        && len > 0
        && let Some(next) = kerm_tui::wrap_index(*selected, delta, len)
    {
        *selected = next;
        *error = None;
    }
}
