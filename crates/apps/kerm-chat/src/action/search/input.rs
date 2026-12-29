//! Keyboard and bracketed-paste input handlers for `Overlay::Search`.

use kerm_tui::{
    CommonGlobalAction, CommonNavAction, ComposerStyle, DispatchOutcome, InlineToken,
    InlineTriggerKind,
    completion::char_col_to_byte,
    event::{KeyCode, KeyEvent, Modifiers},
    is_bare_printable_char, next_completion, prev_completion, replace_inline_token,
    sanitize_pasted_text,
};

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
        DispatchOutcome::Pending(_) | DispatchOutcome::Aborted => return Vec::new(),
        DispatchOutcome::Matched(CommonGlobalAction::FocusNext) => {
            if try_search_operator_tab(state, false) {
                return Vec::new();
            }
            if let Overlay::Search(m) = &state.overlay {
                return switch_search_tab_to(state, m.tab.next());
            }
            return Vec::new();
        }
        DispatchOutcome::Matched(CommonGlobalAction::FocusPrev) => {
            if try_search_operator_tab(state, true) {
                return Vec::new();
            }
            if let Overlay::Search(m) = &state.overlay {
                return switch_search_tab_to(state, m.tab.prev());
            }
            return Vec::new();
        }
        DispatchOutcome::Matched(CommonGlobalAction::Dismiss) => {
            dismiss_search_modal_or_completion(state);
            return Vec::new();
        }
        DispatchOutcome::Unmatched
        | DispatchOutcome::Matched(CommonGlobalAction::Quit | CommonGlobalAction::Redraw) => {}
    }
    if !state.keymap.common.chord.is_pending() {
        if let Some(effects) = handle_search_shortcut_key(state, key) {
            return effects;
        }
        if is_bare_printable_char(key) {
            return edit_search_input(state, |m, _| {
                kerm_tui::apply_composer_key(&mut m.input, key);
            });
        }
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
    let clean = sanitize_pasted_text(text, false);
    if !clean.is_empty() {
        let _ = edit_search_input(state, |m, _| {
            kerm_tui::apply_composer_paste(&mut m.input, &clean);
        });
    }
}

fn handle_search_shortcut_key(state: &mut AppState, key: KeyEvent) -> Option<Vec<Effect>> {
    if key.modifiers == Modifiers::ALT {
        return handle_alt_search_key(state, key.code);
    }
    if key.modifiers == Modifiers::CONTROL {
        return handle_files_ctrl_key(state, key.code);
    }
    None
}

fn handle_alt_search_key(state: &mut AppState, code: KeyCode) -> Option<Vec<Effect>> {
    match code {
        KeyCode::Char(ch @ '1'..='4') => {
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

enum SearchKey {
    Modal(ChatModalAction),
    Nav(CommonNavAction),
    Composer(ChatComposerAction),
}

fn dispatch_search_modal_action(state: &mut AppState, key: KeyEvent) -> Option<Vec<Effect>> {
    let in_saved = matches!(&state.overlay, Overlay::Search(m) if m.tab == SearchTab::Saved);
    match state.keymap.common.chord.dispatch_layers(key, |seq| {
        let modal = if in_saved {
            state
                .keymap
                .modals
                .probe_filtered(seq, |a| matches!(a, ChatModalAction::UnsavePost))
                .map(SearchKey::Modal)
        } else {
            kerm_tui::LayerMatch::None
        };
        modal
            .or_else(|| {
                state
                    .keymap
                    .common
                    .nav
                    .probe(seq)
                    .filter_exact(CommonNavAction::is_basic_picker_nav)
                    .map(SearchKey::Nav)
            })
            .or_else(|| state.keymap.composer.probe(seq).map(SearchKey::Composer))
    }) {
        DispatchOutcome::Matched(SearchKey::Modal(ChatModalAction::UnsavePost)) => {
            Some(unsave_selected_post(state))
        }
        DispatchOutcome::Matched(SearchKey::Nav(CommonNavAction::Cancel)) => {
            dismiss_search_modal_or_completion(state);
            Some(Vec::new())
        }
        DispatchOutcome::Matched(SearchKey::Nav(CommonNavAction::MoveUp)) => {
            Some(move_search_selection(state, -1))
        }
        DispatchOutcome::Matched(SearchKey::Nav(CommonNavAction::MoveDown)) => {
            Some(move_search_selection(state, 1))
        }
        DispatchOutcome::Matched(SearchKey::Nav(CommonNavAction::Confirm)) => {
            Some(confirm_search_modal(state))
        }
        DispatchOutcome::Matched(SearchKey::Composer(ChatComposerAction::ClearInput)) => {
            Some(edit_search_input(state, SearchModalState::clear_input))
        }
        DispatchOutcome::Matched(SearchKey::Composer(ChatComposerAction::Newline))
        | DispatchOutcome::Pending(_)
        | DispatchOutcome::Aborted => Some(Vec::new()),
        DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => None,
    }
}

pub(in crate::action) const fn is_blocked_single_line_newline(key: KeyEvent) -> bool {
    matches!(key.code, KeyCode::Enter | KeyCode::Char('\n' | '\r'))
        || (key.modifiers.contains(Modifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('j' | 'm')))
}

fn dismiss_search_modal_or_completion(state: &mut AppState) {
    let has_completion = matches!(
        &state.overlay,
        Overlay::Search(modal) if state.search_operator_completion(modal).is_some()
    );
    if has_completion {
        if let Overlay::Search(modal) = &mut state.overlay {
            modal.operator_dismissed = true;
            modal.operator_cycle.clear();
        }
        return;
    }
    state.dismiss_overlay();
}

struct OperatorTabStep {
    token_start: usize,
    token_end: usize,
    original_token: String,
    inserted: String,
    can_cycle: bool,
    is_operator_prefix: bool,
    tab: SearchTab,
}

fn resolve_operator_tab_step(state: &AppState, reverse: bool) -> Option<OperatorTabStep> {
    let Overlay::Search(modal) = &state.overlay else {
        return None;
    };
    let completed = state.search_operator_completion(modal)?;
    let line = modal.query();
    let cursor = modal.input.cursor();
    let (row, col) = (cursor.0, cursor.1);
    let current_inserted = modal
        .operator_cycle
        .current_inserted_for(row, col, line)
        .unwrap_or("");
    let original_token = modal
        .operator_cycle
        .active_token_for(row, col, line)
        .map_or_else(
            || {
                let (_, start_byte) = char_col_to_byte(line, completed.token_start);
                let (_, end_byte) = char_col_to_byte(line, completed.token_end);
                line.get(start_byte..end_byte).unwrap_or("").to_owned()
            },
            |token| token.query.to_owned(),
        );
    let replacement = if reverse {
        prev_completion(current_inserted, &completed.candidates)
    } else {
        next_completion(current_inserted, &completed.candidates)
    }?;
    let inserted = sanitize_pasted_text(replacement, false);
    let is_operator_prefix = inserted.ends_with(':');
    Some(OperatorTabStep {
        token_start: completed.token_start,
        token_end: completed.token_end,
        original_token,
        inserted,
        can_cycle: !is_operator_prefix && completed.candidates.len() > 1,
        is_operator_prefix,
        tab: modal.tab,
    })
}

fn try_search_operator_tab(state: &mut AppState, reverse: bool) -> bool {
    let Some(step) = resolve_operator_tab_step(state, reverse) else {
        return false;
    };
    let next_id = (!step.is_operator_prefix).then(|| state.next_search_request_id());
    let theme = state.theme;
    let Overlay::Search(modal) = &mut state.overlay else {
        return false;
    };
    let placeholder = modal.placeholder();
    let style = ComposerStyle::new(&theme, &placeholder, true);
    replace_inline_token(
        &mut modal.input,
        style,
        step.token_start,
        step.token_end,
        &step.inserted,
    );
    modal.operator_dismissed = false;
    if step.can_cycle {
        modal.operator_cycle.record(
            0,
            InlineToken {
                kind: InlineTriggerKind::SearchOperator,
                start_char: step.token_start,
                end_char: step.token_end,
                query: &step.original_token,
            },
            step.inserted,
        );
    } else {
        modal.operator_cycle.clear();
    }
    if let Some(req_id) = next_id {
        if step.tab == SearchTab::Search {
            modal.reset_search_results(req_id);
        } else if step.tab == SearchTab::Files {
            modal.reset_file_results(req_id);
        }
    } else {
        modal.debounce_ticks = 0;
    }
    true
}
