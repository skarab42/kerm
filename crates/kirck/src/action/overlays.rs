//! Keyboard handlers for modal overlays (Help, Quick Switcher) and the onboarding screen.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kchat_api::BearerToken;
use rust_i18n::t;

use super::{Effect, workspace::open_selected_channel};
use crate::state::{AppState, FocusPane, OnboardingState, Overlay, Screen};

pub(super) fn handle_overlay_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match state.overlay {
        Overlay::Help => {
            if matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q')) {
                state.overlay = Overlay::None;
                state.sync_composer_focus();
            }
            Vec::new()
        }
        Overlay::QuickSwitcher(_) => handle_switcher_key(state, key),
        Overlay::None => Vec::new(),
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
        Overlay::Help | Overlay::None => None,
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
