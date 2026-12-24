//! Shared navigation key dispatch for non-filterable list modals (`/reminders`, `/pins`).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_tui::{CommonNavAction, DispatchOutcome};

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
