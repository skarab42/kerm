//! Keyboard and bracketed-paste input handlers for `Overlay::Search`.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_tui::{CommonGlobalAction, CommonNavAction, DispatchOutcome, is_bare_printable_char};

use super::{
    confirm_search_modal, cycle_file_type_filter, edit_search_input,
    jump_to_selected_search_file_post, move_search_selection, open_selected_search_file,
    switch_search_tab_to, unsave_selected_post,
};
use crate::{
    action::Effect,
    keymap::{ChatComposerAction, ChatModalAction},
    state::{AppState, Overlay, SearchModalState, SearchTab},
};

/// Handles keyboard events while `Overlay::Search` is active.
pub(in crate::action) fn handle_search_modal_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    match common_outcome {
        DispatchOutcome::Pending(_) => return Vec::new(),
        DispatchOutcome::Matched(CommonGlobalAction::FocusNext) => {
            if let Overlay::Search(m) = &state.overlay {
                return switch_search_tab_to(state, m.tab.next());
            }
            return Vec::new();
        }
        DispatchOutcome::Matched(CommonGlobalAction::FocusPrev) => {
            if let Overlay::Search(m) = &state.overlay {
                return switch_search_tab_to(state, m.tab.prev());
            }
            return Vec::new();
        }
        DispatchOutcome::Matched(CommonGlobalAction::Dismiss) => {
            state.dismiss_overlay();
            return Vec::new();
        }
        DispatchOutcome::Unmatched
        | DispatchOutcome::Matched(CommonGlobalAction::Quit | CommonGlobalAction::Redraw) => {}
    }
    if let Some(effects) = handle_search_shortcut_key(state, key) {
        return effects;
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

fn handle_search_shortcut_key(state: &mut AppState, key: KeyEvent) -> Option<Vec<Effect>> {
    if key.modifiers == KeyModifiers::ALT {
        return handle_alt_search_key(state, key.code);
    }
    if key.modifiers == KeyModifiers::CONTROL {
        return handle_files_ctrl_key(state, key.code);
    }
    None
}

fn handle_alt_search_key(state: &mut AppState, code: KeyCode) -> Option<Vec<Effect>> {
    match code {
        KeyCode::Char(ch @ '1'..='3') => {
            let tab = SearchTab::from_index(usize::from(ch as u8 - b'1'))?;
            Some(switch_search_tab_to(state, tab))
        }
        KeyCode::Left if is_files_tab(state) => Some(cycle_file_type_filter(state, false)),
        KeyCode::Right if is_files_tab(state) => Some(cycle_file_type_filter(state, true)),
        _ => None,
    }
}

fn handle_files_ctrl_key(state: &mut AppState, code: KeyCode) -> Option<Vec<Effect>> {
    if !is_files_tab(state) {
        return None;
    }
    match code {
        KeyCode::Char('o' | 'O') => Some(open_selected_search_file(state)),
        KeyCode::Char('g' | 'G') => Some(jump_to_selected_search_file_post(state)),
        _ => None,
    }
}

fn is_files_tab(state: &AppState) -> bool {
    matches!(&state.overlay, Overlay::Search(m) if m.tab == SearchTab::Files)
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
            return Some(move_search_selection(state, -1));
        }
        DispatchOutcome::Matched(CommonNavAction::MoveDown) => {
            return Some(move_search_selection(state, 1));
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
