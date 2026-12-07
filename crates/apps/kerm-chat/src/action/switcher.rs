//! Keyboard and selection handlers for the `Ctrl+K` quick-switcher modal.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{Effect, workspace::open_selected_channel};
use crate::state::{AppState, FocusPane, Overlay};

pub(super) fn handle_switcher_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Esc => {
            state.overlay = Overlay::None;
            state.sync_composer_focus();
            Vec::new()
        }
        KeyCode::Enter => confirm_switcher_selection(state),
        KeyCode::Up => {
            move_switcher_selection(state, -1);
            Vec::new()
        }
        KeyCode::Down => {
            move_switcher_selection(state, 1);
            Vec::new()
        }
        KeyCode::Char('p') if ctrl => {
            move_switcher_selection(state, -1);
            Vec::new()
        }
        KeyCode::Char('n') if ctrl => {
            move_switcher_selection(state, 1);
            Vec::new()
        }
        KeyCode::Char('u') if ctrl => {
            if let Overlay::QuickSwitcher(sw) = &mut state.overlay {
                sw.query.clear();
                sw.selected = 0;
            }
            Vec::new()
        }
        KeyCode::Backspace => {
            if let Overlay::QuickSwitcher(sw) = &mut state.overlay {
                sw.query.pop();
                sw.selected = 0;
            }
            Vec::new()
        }
        KeyCode::Char(ch) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
            if let Overlay::QuickSwitcher(sw) = &mut state.overlay {
                sw.query.push(ch);
                sw.selected = 0;
            }
            Vec::new()
        }
        _ => Vec::new(),
    }
}

pub(super) fn move_switcher_selection(state: &mut AppState, delta: isize) {
    let Overlay::QuickSwitcher(sw) = &state.overlay else {
        return;
    };
    let count = state.filtered_switcher_entries(&sw.query).len();
    if count == 0 {
        return;
    }
    let next = (sw.selected.cast_signed() + delta).rem_euclid(count.cast_signed());
    if let (Overlay::QuickSwitcher(sw), Ok(idx)) = (&mut state.overlay, usize::try_from(next)) {
        sw.selected = idx;
    }
}

fn confirm_switcher_selection(state: &mut AppState) -> Vec<Effect> {
    let target_id = match &state.overlay {
        Overlay::QuickSwitcher(sw) => {
            let entries = state.filtered_switcher_entries(&sw.query);
            entries.get(sw.selected).map(|entry| entry.channel.id)
        }
        Overlay::Help
        | Overlay::ThemePicker(_)
        | Overlay::StatusPicker(_)
        | Overlay::WorkspacePicker(_)
        | Overlay::DeleteConfirm(_)
        | Overlay::ReactionPicker(_)
        | Overlay::MediaPreview(_)
        | Overlay::None => None,
    };
    state.overlay = Overlay::None;
    let Some(channel_id) = target_id else {
        state.sync_composer_focus();
        return Vec::new();
    };
    state.select_channel_by_id(channel_id);
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    open_selected_channel(state)
}
