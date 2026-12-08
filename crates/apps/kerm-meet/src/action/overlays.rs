//! Overlay modal key handlers delegating `/theme` picker logic to `kerm-tui`.

use crossterm::event::{KeyCode, KeyEvent};
use kerm_tui::ThemePickerOutcome;

use super::Effect;
use crate::state::{AppState, Overlay};

pub(super) fn handle_overlay_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match state.overlay {
        Overlay::None => Vec::new(),
        Overlay::Help { scroll } => handle_help_key(state, scroll, key),
        Overlay::ThemePicker(mut picker) => match picker.handle_key(key) {
            ThemePickerOutcome::Preview(preset) => {
                state.set_theme(preset);
                state.overlay = Overlay::ThemePicker(picker);
                Vec::new()
            }
            ThemePickerOutcome::Apply(preset) => {
                state.set_theme(preset);
                state.overlay = Overlay::None;
                vec![Effect::SaveTheme(preset)]
            }
            ThemePickerOutcome::Cancel(original) => {
                state.set_theme(original);
                state.overlay = Overlay::None;
                Vec::new()
            }
            ThemePickerOutcome::Unhandled => Vec::new(),
        },
    }
}

fn handle_help_key(state: &mut AppState, scroll: u16, key: KeyEvent) -> Vec<Effect> {
    let max_scroll = state.layout.get().help_max_scroll;
    match key.code {
        KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => {
            state.overlay = Overlay::None;
        }
        KeyCode::Up | KeyCode::Char('k') => {
            state.overlay = Overlay::Help {
                scroll: scroll.saturating_sub(1),
            };
        }
        KeyCode::Down | KeyCode::Char('j') => {
            state.overlay = Overlay::Help {
                scroll: scroll.saturating_add(1).min(max_scroll),
            };
        }
        KeyCode::PageUp => {
            state.overlay = Overlay::Help {
                scroll: scroll.saturating_sub(6),
            };
        }
        KeyCode::PageDown => {
            state.overlay = Overlay::Help {
                scroll: scroll.saturating_add(6).min(max_scroll),
            };
        }
        _ => {}
    }
    Vec::new()
}
