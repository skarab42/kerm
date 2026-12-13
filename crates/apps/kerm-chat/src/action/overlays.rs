//! Keyboard handlers for modal overlays (Help, Delete Confirm, Workspace/Status/Theme pickers).

use crossterm::event::{KeyCode, KeyEvent};
use kerm_chat_api::models::user::PresenceState;
use kerm_tui::{ListPickerAction, handle_list_picker_key, wrap_index};

pub(super) use super::switcher::{confirm_switcher_selection, move_switcher_selection};
use super::{
    Effect, PostEffect,
    dm::handle_dm_picker_key,
    media::handle_media_preview_key,
    notify::handle_notify_settings_key,
    reactions::handle_reaction_picker_key,
    search::handle_search_modal_key,
    status_cmd::{
        apply_keymap_preset, apply_theme_preset, emit_clear_custom_status, emit_status_update,
    },
    switcher::handle_switcher_key,
    workspace::switch_to_workspace,
};
use crate::state::{AppState, Overlay};

pub(super) fn handle_overlay_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match state.overlay {
        Overlay::Help => handle_help_modal_key(state, key),
        Overlay::QuickSwitcher(_) => handle_switcher_key(state, key),
        Overlay::ThemePicker(_) => handle_theme_picker_key(state, key),
        Overlay::KeymapPicker(_) => handle_keymap_picker_key(state, key),
        Overlay::StatusPicker(_) => handle_status_picker_key(state, key),
        Overlay::WorkspacePicker(_) => handle_workspace_picker_key(state, key),
        Overlay::DeleteConfirm(_) => handle_delete_confirm_key(state, key),
        Overlay::ReactionPicker(_) => handle_reaction_picker_key(state, key),
        Overlay::MediaPreview(_) => handle_media_preview_key(state, key),
        Overlay::Search(_) => handle_search_modal_key(state, key),
        Overlay::NotifySettings(_) => handle_notify_settings_key(state, key),
        Overlay::DmPicker(_) => handle_dm_picker_key(state, key),
        Overlay::None => Vec::new(),
    }
}

fn handle_help_modal_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let max_scroll = state.layout.get().overlay_max_scroll;
    match kerm_tui::handle_help_modal_key(
        &mut state.keymap.common.nav,
        state.help_scroll,
        max_scroll,
        key,
    ) {
        kerm_tui::HelpModalOutcome::Close => {
            state.dismiss_overlay();
        }
        kerm_tui::HelpModalOutcome::Scroll(next) => {
            state.help_scroll = next;
        }
        kerm_tui::HelpModalOutcome::Unhandled => {}
    }
    Vec::new()
}

fn handle_delete_confirm_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match key.code {
        KeyCode::Enter | KeyCode::Char('y' | 'Y') => confirm_delete_post(state),
        KeyCode::Esc | KeyCode::Char('n' | 'N' | 'q') => {
            state.dismiss_overlay();
            Vec::new()
        }
        _ => Vec::new(),
    }
}

pub(super) fn confirm_delete_post(state: &mut AppState) -> Vec<Effect> {
    let Overlay::DeleteConfirm(confirm) = state.take_overlay() else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    vec![Effect::Post(PostEffect::DeletePost {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        channel_id: confirm.channel_id,
        post_id: confirm.post_id,
    })]
}

fn handle_workspace_picker_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match handle_list_picker_key(&mut state.keymap.common.nav, key) {
        ListPickerAction::Cancel => {
            state.dismiss_overlay();
            Vec::new()
        }
        ListPickerAction::Confirm => confirm_workspace_picker(state),
        ListPickerAction::Move(delta) => {
            move_workspace_picker(state, delta);
            Vec::new()
        }
        ListPickerAction::QueryChanged | ListPickerAction::Unhandled => Vec::new(),
    }
}

pub(super) fn move_workspace_picker(state: &mut AppState, delta: isize) {
    let len = state.servers.len();
    if let Overlay::WorkspacePicker(picker) = &mut state.overlay
        && let Some(idx) = wrap_index(picker.selected, delta, len)
    {
        picker.selected = idx;
    }
}

pub(super) fn confirm_workspace_picker(state: &mut AppState) -> Vec<Effect> {
    let Overlay::WorkspacePicker(picker) = state.take_overlay() else {
        return Vec::new();
    };
    let Some(server) = state.servers.get(picker.selected) else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let display_name = server.display_name.clone();
    switch_to_workspace(state, subdomain, &display_name)
}

fn handle_status_picker_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if matches!(key.code, KeyCode::Char('x') | KeyCode::Delete) && state.my_custom_status.is_some()
    {
        state.dismiss_overlay();
        return emit_clear_custom_status(state);
    }
    match handle_list_picker_key(&mut state.keymap.common.nav, key) {
        ListPickerAction::Cancel => {
            state.dismiss_overlay();
            Vec::new()
        }
        ListPickerAction::Confirm => confirm_status_picker(state),
        ListPickerAction::Move(delta) => {
            move_status_picker(state, delta);
            Vec::new()
        }
        ListPickerAction::QueryChanged | ListPickerAction::Unhandled => Vec::new(),
    }
}

pub(super) fn move_status_picker(state: &mut AppState, delta: isize) {
    if let Overlay::StatusPicker(picker) = &mut state.overlay
        && let Some(idx) = wrap_index(picker.selected, delta, PresenceState::STANDARD.len())
    {
        picker.selected = idx;
    }
}

pub(super) fn confirm_status_picker(state: &mut AppState) -> Vec<Effect> {
    let Overlay::StatusPicker(picker) = state.take_overlay() else {
        return Vec::new();
    };
    let Some(status) = PresenceState::STANDARD.get(picker.selected).cloned() else {
        return Vec::new();
    };
    emit_status_update(state, status)
}

fn handle_theme_picker_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let Overlay::ThemePicker(picker) = &mut state.overlay else {
        return Vec::new();
    };
    match picker.handle_key(&mut state.keymap.common.nav, key) {
        kerm_tui::ThemePickerOutcome::Preview(preset) => {
            state.apply_theme(preset);
            Vec::new()
        }
        kerm_tui::ThemePickerOutcome::Apply(_) => confirm_preset_picker(state),
        kerm_tui::ThemePickerOutcome::Cancel(_) => {
            state.dismiss_overlay();
            Vec::new()
        }
        kerm_tui::ThemePickerOutcome::Unhandled => Vec::new(),
    }
}

fn handle_keymap_picker_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let Overlay::KeymapPicker(picker) = &mut state.overlay else {
        return Vec::new();
    };
    match picker.handle_key(&mut state.keymap.common.nav, key) {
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
        let _ = picker.move_by(delta);
    }
}

pub(super) fn move_theme_picker(state: &mut AppState, delta: isize) {
    let Overlay::ThemePicker(picker) = &mut state.overlay else {
        return;
    };
    if let Some(preset) = picker.move_by(delta) {
        state.apply_theme(preset);
    }
}

pub(super) fn confirm_preset_picker(state: &mut AppState) -> Vec<Effect> {
    match state.take_overlay() {
        Overlay::ThemePicker(picker) => apply_theme_preset(state, picker.current_selection()),
        Overlay::KeymapPicker(picker) => apply_keymap_preset(state, picker.current_selection()),
        _ => Vec::new(),
    }
}
