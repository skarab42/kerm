//! Keyboard handler for the API-token onboarding screen.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::BearerToken;
use rust_i18n::t;

use super::Effect;
use crate::state::{AppState, OnboardingState, Screen};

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
