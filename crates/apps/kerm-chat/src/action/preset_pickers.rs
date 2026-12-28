//! Theme and keymap preset picker modal keyboard and selection handlers.

use kerm_tui::{CommonGlobalAction, DispatchOutcome, event::KeyEvent};

use super::{
    Effect, SessionEffect, keymap_cmd::apply_keymap_name_cmd, status_cmd::apply_theme_name_cmd,
};
use crate::state::{AppState, Overlay};

pub(super) fn handle_theme_picker_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    let Overlay::ThemePicker(picker) = &mut state.overlay else {
        return Vec::new();
    };
    match picker.handle_key(
        &mut state.keymap.common.nav,
        common_outcome,
        key,
        &state.theme_registry,
    ) {
        kerm_tui::ThemePickerOutcome::Preview(name) => {
            state.apply_theme_preview(&name);
            Vec::new()
        }
        kerm_tui::ThemePickerOutcome::Apply(_) => confirm_preset_picker(state),
        kerm_tui::ThemePickerOutcome::Cancel(_) => {
            state.dismiss_overlay();
            Vec::new()
        }
        kerm_tui::ThemePickerOutcome::ToggleAuto => {
            state.theme_auto = !state.theme_auto;
            vec![Effect::Session(SessionEffect::SaveThemeAuto(
                state.theme_auto,
            ))]
        }
        kerm_tui::ThemePickerOutcome::Unhandled => Vec::new(),
    }
}

pub(super) fn handle_keymap_picker_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    let Overlay::KeymapPicker(picker) = &mut state.overlay else {
        return Vec::new();
    };
    match picker.handle_key(
        &mut state.keymap.common.nav,
        common_outcome,
        key,
        &state.keymap_registry,
    ) {
        kerm_tui::KeymapPickerOutcome::Moved(_) | kerm_tui::KeymapPickerOutcome::Unhandled => {
            Vec::new()
        }
        kerm_tui::KeymapPickerOutcome::Apply(_) => confirm_preset_picker(state),
        kerm_tui::KeymapPickerOutcome::Cancel(_) => {
            state.dismiss_overlay();
            Vec::new()
        }
    }
}

pub(super) fn move_keymap_picker(state: &mut AppState, delta: isize) {
    if let Overlay::KeymapPicker(picker) = &mut state.overlay {
        let _ = picker.move_by(delta, &state.keymap_registry);
    }
}

pub(super) fn move_theme_picker(state: &mut AppState, delta: isize) {
    let Overlay::ThemePicker(picker) = &mut state.overlay else {
        return;
    };
    if let Some(name) = picker.move_by(delta, &state.theme_registry) {
        state.apply_theme_preview(&name);
    }
}

pub(super) fn confirm_preset_picker(state: &mut AppState) -> Vec<Effect> {
    match state.take_overlay() {
        Overlay::ThemePicker(picker) => {
            let selected = picker.current_selection(&state.theme_registry);
            apply_theme_name_cmd(state, &selected)
        }
        Overlay::KeymapPicker(picker) => {
            let selected = picker.current_selection(&state.keymap_registry);
            apply_keymap_name_cmd(state, &selected)
        }
        _ => Vec::new(),
    }
}
