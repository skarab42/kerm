//! Keyboard handlers for modal overlays (Help, Delete Confirm, Workspace/Status/Theme pickers).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::models::user::PresenceState;
use kerm_tui::ThemePreset;
use rust_i18n::t;

pub(super) use super::switcher::move_switcher_selection;
use super::{
    Effect,
    commands::switch_to_workspace,
    media::handle_media_preview_key,
    reactions::handle_reaction_picker_key,
    status_cmd::{emit_clear_custom_status, emit_status_update},
    switcher::handle_switcher_key,
};
use crate::state::{AppState, Overlay};

pub(super) fn handle_overlay_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match state.overlay {
        Overlay::Help => handle_help_modal_key(state, key),
        Overlay::QuickSwitcher(_) => handle_switcher_key(state, key),
        Overlay::ThemePicker(_) => handle_theme_picker_key(state, key),
        Overlay::StatusPicker(_) => handle_status_picker_key(state, key),
        Overlay::WorkspacePicker(_) => handle_workspace_picker_key(state, key),
        Overlay::DeleteConfirm(_) => handle_delete_confirm_key(state, key),
        Overlay::ReactionPicker(_) => handle_reaction_picker_key(state, key),
        Overlay::MediaPreview(_) => handle_media_preview_key(state, key),
        Overlay::None => Vec::new(),
    }
}

fn handle_help_modal_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let max_scroll = state.layout.get().help_max_scroll;
    match key.code {
        KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => {
            state.help_scroll = 0;
            state.overlay = Overlay::None;
            state.sync_composer_focus();
        }
        KeyCode::Up | KeyCode::Char('k') => {
            state.help_scroll = state.help_scroll.saturating_sub(1);
        }
        KeyCode::Down | KeyCode::Char('j') => {
            state.help_scroll = state.help_scroll.saturating_add(1).min(max_scroll);
        }
        KeyCode::PageUp => {
            state.help_scroll = state.help_scroll.saturating_sub(6);
        }
        KeyCode::PageDown => {
            state.help_scroll = state.help_scroll.saturating_add(6).min(max_scroll);
        }
        _ => {}
    }
    Vec::new()
}

fn handle_delete_confirm_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match key.code {
        KeyCode::Enter | KeyCode::Char('y' | 'Y') => confirm_delete_post(state),
        KeyCode::Esc | KeyCode::Char('n' | 'N' | 'q') => {
            state.overlay = Overlay::None;
            state.sync_composer_focus();
            Vec::new()
        }
        _ => Vec::new(),
    }
}

pub(super) fn confirm_delete_post(state: &mut AppState) -> Vec<Effect> {
    let Overlay::DeleteConfirm(confirm) = std::mem::take(&mut state.overlay) else {
        return Vec::new();
    };
    state.sync_composer_focus();
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    vec![Effect::DeletePost {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        channel_id: confirm.channel_id,
        post_id: confirm.post_id,
    }]
}

fn handle_workspace_picker_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => {
            state.overlay = Overlay::None;
            state.sync_composer_focus();
            Vec::new()
        }
        KeyCode::Enter => confirm_workspace_picker(state),
        KeyCode::Tab | KeyCode::Down | KeyCode::Char('j') => {
            move_workspace_picker(state, 1);
            Vec::new()
        }
        KeyCode::BackTab | KeyCode::Up | KeyCode::Char('k') => {
            move_workspace_picker(state, -1);
            Vec::new()
        }
        KeyCode::Char('n') if ctrl => {
            move_workspace_picker(state, 1);
            Vec::new()
        }
        KeyCode::Char('p') if ctrl => {
            move_workspace_picker(state, -1);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

pub(super) fn move_workspace_picker(state: &mut AppState, delta: isize) {
    let Overlay::WorkspacePicker(mut picker) = state.overlay else {
        return;
    };
    let count = state.servers.len();
    if count == 0 {
        return;
    }
    let next = (picker.selected.cast_signed() + delta).rem_euclid(count.cast_signed());
    if let Ok(idx) = usize::try_from(next) {
        picker.selected = idx;
        state.overlay = Overlay::WorkspacePicker(picker);
    }
}

pub(super) fn confirm_workspace_picker(state: &mut AppState) -> Vec<Effect> {
    let Overlay::WorkspacePicker(picker) = state.overlay else {
        return Vec::new();
    };
    state.overlay = Overlay::None;
    state.sync_composer_focus();
    let Some(server) = state.servers.get(picker.selected) else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let display_name = server.display_name.clone();
    switch_to_workspace(state, subdomain, &display_name)
}

fn handle_status_picker_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => {
            state.overlay = Overlay::None;
            state.sync_composer_focus();
            Vec::new()
        }
        KeyCode::Enter => confirm_status_picker(state),
        KeyCode::Char('x') | KeyCode::Delete if state.my_custom_status.is_some() => {
            state.overlay = Overlay::None;
            state.sync_composer_focus();
            emit_clear_custom_status(state)
        }
        KeyCode::Tab | KeyCode::Down | KeyCode::Char('j') => {
            move_status_picker(state, 1);
            Vec::new()
        }
        KeyCode::BackTab | KeyCode::Up | KeyCode::Char('k') => {
            move_status_picker(state, -1);
            Vec::new()
        }
        KeyCode::Char('n') if ctrl => {
            move_status_picker(state, 1);
            Vec::new()
        }
        KeyCode::Char('p') if ctrl => {
            move_status_picker(state, -1);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

pub(super) fn move_status_picker(state: &mut AppState, delta: isize) {
    let Overlay::StatusPicker(mut picker) = state.overlay else {
        return;
    };
    let count = PresenceState::STANDARD.len();
    let next = (picker.selected.cast_signed() + delta).rem_euclid(count.cast_signed());
    if let Ok(idx) = usize::try_from(next) {
        picker.selected = idx;
        state.overlay = Overlay::StatusPicker(picker);
    }
}

pub(super) fn confirm_status_picker(state: &mut AppState) -> Vec<Effect> {
    let Overlay::StatusPicker(picker) = state.overlay else {
        return Vec::new();
    };
    state.overlay = Overlay::None;
    state.sync_composer_focus();
    let Some(status) = PresenceState::STANDARD.get(picker.selected).cloned() else {
        return Vec::new();
    };
    emit_status_update(state, status)
}

fn handle_theme_picker_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => {
            cancel_theme_picker(state);
            Vec::new()
        }
        KeyCode::Enter => confirm_theme_picker(state),
        KeyCode::Tab | KeyCode::Down | KeyCode::Char('j') => {
            move_theme_picker(state, 1);
            Vec::new()
        }
        KeyCode::BackTab | KeyCode::Up | KeyCode::Char('k') => {
            move_theme_picker(state, -1);
            Vec::new()
        }
        KeyCode::Char('n') if ctrl => {
            move_theme_picker(state, 1);
            Vec::new()
        }
        KeyCode::Char('p') if ctrl => {
            move_theme_picker(state, -1);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

pub(super) fn move_theme_picker(state: &mut AppState, delta: isize) {
    let Overlay::ThemePicker(mut picker) = state.overlay else {
        return;
    };
    let count = ThemePreset::ALL.len();
    if count == 0 {
        return;
    }
    let next = (picker.selected.cast_signed() + delta).rem_euclid(count.cast_signed());
    if let Ok(idx) = usize::try_from(next)
        && let Some(&preset) = ThemePreset::ALL.get(idx)
    {
        picker.selected = idx;
        state.overlay = Overlay::ThemePicker(picker);
        state.apply_theme(preset);
    }
}

pub(super) fn confirm_theme_picker(state: &mut AppState) -> Vec<Effect> {
    let Overlay::ThemePicker(picker) = state.overlay else {
        return Vec::new();
    };
    let preset = ThemePreset::ALL
        .get(picker.selected)
        .copied()
        .unwrap_or(picker.original);
    state.overlay = Overlay::None;
    state.apply_theme(preset);
    state.sync_composer_focus();
    state.set_info(t!("cmd.theme_switched", theme = preset.as_str()).into_owned());
    vec![Effect::SaveTheme(preset)]
}

pub(super) fn cancel_theme_picker(state: &mut AppState) {
    if let Overlay::ThemePicker(picker) = state.overlay {
        state.overlay = Overlay::None;
        state.apply_theme(picker.original);
        state.sync_composer_focus();
    }
}
