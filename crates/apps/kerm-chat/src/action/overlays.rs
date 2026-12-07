//! Keyboard handlers for modal overlays (Help, Quick Switcher) and the onboarding screen.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::{BearerToken, models::user::PresenceState};
use kerm_tui::ThemePreset;
use rust_i18n::t;

use super::{
    Effect,
    commands::{emit_clear_custom_status, emit_status_update, switch_to_workspace},
    media::handle_media_preview_key,
    reactions::handle_reaction_picker_key,
    workspace::open_selected_channel,
};
use crate::state::{AppState, FocusPane, OnboardingState, Overlay, Screen};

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

fn handle_switcher_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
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

pub(super) fn handle_onboarding_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let Screen::Onboarding(onboarding) = &mut state.screen else {
        return Vec::new();
    };
    if onboarding.verifying {
        return Vec::new();
    }

    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('u') {
        onboarding.token_input.clear();
        onboarding.error = None;
        return Vec::new();
    }

    match key.code {
        KeyCode::Tab => {
            onboarding.save_token = !onboarding.save_token;
            Vec::new()
        }
        KeyCode::Backspace => {
            onboarding.token_input.pop();
            onboarding.error = None;
            Vec::new()
        }
        KeyCode::Enter => {
            let generation = state.workspace_generation.wrapping_add(1);
            let effects = submit_onboarding_token(onboarding, generation);
            if !effects.is_empty() {
                state.workspace_generation = generation;
            }
            effects
        }
        KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            onboarding.token_input.push(ch);
            onboarding.error = None;
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn submit_onboarding_token(onboarding: &mut OnboardingState, generation: u64) -> Vec<Effect> {
    let Ok(token) = BearerToken::parse(&onboarding.token_input) else {
        onboarding.error = Some(t!("error.invalid_token").into_owned());
        return Vec::new();
    };

    onboarding.verifying = true;
    onboarding.error = None;
    vec![Effect::ConnectWithToken {
        token,
        save_token: onboarding.save_token,
        generation,
    }]
}
