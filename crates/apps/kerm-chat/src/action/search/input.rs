//! Keyboard and bracketed-paste input handlers for `Overlay::Search`.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_tui::{CommonGlobalAction, CommonNavAction, DispatchOutcome, is_bare_printable_char};

use super::{
    confirm_search_modal, edit_search_input, move_search_selection, switch_search_tab,
    unsave_selected_post,
};
use crate::{
    action::Effect,
    keymap::{ChatComposerAction, ChatModalAction},
    state::{AppState, SearchModalState},
};

/// Handles keyboard events while `Overlay::Search` is active.
pub(in crate::action) fn handle_search_modal_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    match common_outcome {
        DispatchOutcome::Pending(_) => return Vec::new(),
        DispatchOutcome::Matched(CommonGlobalAction::FocusNext | CommonGlobalAction::FocusPrev) => {
            return switch_search_tab(state);
        }
        DispatchOutcome::Matched(CommonGlobalAction::Dismiss) => {
            state.dismiss_overlay();
            return Vec::new();
        }
        DispatchOutcome::Unmatched
        | DispatchOutcome::Matched(CommonGlobalAction::Quit | CommonGlobalAction::Redraw) => {}
    }
    if state.keymap.pending_prefix().is_none() && is_bare_printable_char(key) {
        return edit_search_input(state, |m, _| {
            kerm_tui::apply_composer_key(&mut m.input, key);
        });
    }
    if let Some(effects) = dispatch_search_modal_action(state, key) {
        return effects;
    }
    if is_blocked_single_line_newline(key) {
        return Vec::new();
    }
    edit_search_input(state, |m, _| {
        kerm_tui::apply_composer_key(&mut m.input, key);
    })
}

/// Inserts sanitized single-line pasted text at the Search/Saved input cursor.
pub(in crate::action) fn paste_search_input(state: &mut AppState, text: &str) {
    let clean = kerm_tui::sanitize_pasted_text(text, false);
    if !clean.is_empty() {
        let _ = edit_search_input(state, |m, _| {
            kerm_tui::apply_composer_paste(&mut m.input, &clean);
        });
    }
}

fn dispatch_search_modal_action(state: &mut AppState, key: KeyEvent) -> Option<Vec<Effect>> {
    match state.keymap.modals.dispatch(key) {
        DispatchOutcome::Matched(ChatModalAction::UnsavePost) => {
            return Some(unsave_selected_post(state));
        }
        DispatchOutcome::Pending(_) => return Some(Vec::new()),
        DispatchOutcome::Unmatched | DispatchOutcome::Matched(_) => {}
    }
    match state.keymap.common.nav.dispatch(key) {
        DispatchOutcome::Matched(CommonNavAction::Cancel) => {
            state.dismiss_overlay();
            return Some(Vec::new());
        }
        DispatchOutcome::Matched(CommonNavAction::MoveUp) => {
            move_search_selection(state, -1);
            return Some(Vec::new());
        }
        DispatchOutcome::Matched(CommonNavAction::MoveDown) => {
            move_search_selection(state, 1);
            return Some(Vec::new());
        }
        DispatchOutcome::Matched(CommonNavAction::Confirm) => {
            return Some(confirm_search_modal(state));
        }
        DispatchOutcome::Pending(_) => return Some(Vec::new()),
        _ => {}
    }
    match state.keymap.composer.dispatch(key) {
        DispatchOutcome::Matched(ChatComposerAction::ClearInput) => {
            Some(edit_search_input(state, SearchModalState::clear_input))
        }
        DispatchOutcome::Matched(ChatComposerAction::Newline) | DispatchOutcome::Pending(_) => {
            Some(Vec::new())
        }
        _ => None,
    }
}

pub(in crate::action) const fn is_blocked_single_line_newline(key: KeyEvent) -> bool {
    matches!(key.code, KeyCode::Enter | KeyCode::Char('\n' | '\r'))
        || (key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('j' | 'm')))
}
