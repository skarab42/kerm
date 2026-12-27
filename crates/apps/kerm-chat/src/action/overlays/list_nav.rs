//! Shared navigation key dispatch for non-filterable list modals (`/reminders`, `/pins`).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_tui::{CommonModalAction, CommonNavAction, DispatchOutcome};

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

/// Maps standard list-modal navigation keys (`Esc`/`q`, `↑`/`↓`/`j`/`k`/`Ctrl+P`/`Ctrl+N`,
/// `Home`/`End`/`G`, `Enter`, and `[common.nav]` bindings) into a [`ListModalNav`].
pub(crate) fn dispatch_list_modal_nav(
    nav: &mut kerm_tui::Keymap<CommonNavAction>,
    key: KeyEvent,
) -> ListModalNav {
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
