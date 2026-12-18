//! Keyboard handler for the 2-field API-token onboarding screen.

use crossterm::event::{KeyCode, KeyEvent};
use kerm_chat_api::BearerToken;
use kerm_tui::{
    CommonGlobalAction, CommonModalAction, CommonNavAction, DispatchOutcome, is_bare_printable_char,
};
use rust_i18n::t;

use super::{Effect, SessionEffect};
use crate::state::{
    AppState, OnboardingFeedback, OnboardingFocus, OnboardingState, Screen,
    cycle_onboarding_save_mode,
};

pub(super) fn handle_onboarding_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    let focus = match &state.screen {
        Screen::Onboarding(o) if !o.is_verifying() => o.focus,
        _ => return Vec::new(),
    };
    if matches!(common_outcome, DispatchOutcome::Pending(_)) {
        return Vec::new();
    }
    if matches!(
        common_outcome,
        DispatchOutcome::Matched(CommonGlobalAction::FocusNext | CommonGlobalAction::FocusPrev)
    ) {
        toggle_focus(state);
        return Vec::new();
    }
    if let Some(effects) = dispatch_confirm(state, key) {
        return effects;
    }
    match focus {
        OnboardingFocus::TokenInput => handle_token_input_key(state, key),
        OnboardingFocus::StorageMode => handle_storage_mode_key(state, key),
    }
    Vec::new()
}

fn dispatch_confirm(state: &mut AppState, key: KeyEvent) -> Option<Vec<Effect>> {
    if !state.keymap.common.nav.is_pending() && is_bare_printable_char(key) {
        return None;
    }
    match state.keymap.common.nav.dispatch(key) {
        DispatchOutcome::Matched(CommonNavAction::Confirm) => Some(submit_onboarding(state)),
        DispatchOutcome::Pending(_) => Some(Vec::new()),
        _ => None,
    }
}

fn handle_token_input_key(state: &mut AppState, key: KeyEvent) {
    if key.code == KeyCode::Down {
        if let Screen::Onboarding(onboarding) = &mut state.screen {
            onboarding.focus = OnboardingFocus::StorageMode;
        }
        return;
    }
    if let Screen::Onboarding(onboarding) = &mut state.screen
        && kerm_tui::apply_line_key(&mut onboarding.token_input, key)
    {
        onboarding.clear_feedback();
    }
}

fn handle_storage_mode_key(state: &mut AppState, key: KeyEvent) {
    if matches!(
        state.keymap.common.modal.dispatch(key),
        DispatchOutcome::Matched(CommonModalAction::Toggle)
    ) {
        cycle_save_mode(state, true);
        return;
    }
    match key.code {
        KeyCode::Down => cycle_save_mode(state, true),
        KeyCode::Up => cycle_save_mode(state, false),
        _ => {}
    }
}

fn toggle_focus(state: &mut AppState) {
    if let Screen::Onboarding(onboarding) = &mut state.screen {
        onboarding.focus = onboarding.focus.toggle();
    }
}

fn cycle_save_mode(state: &mut AppState, forward: bool) {
    if let Screen::Onboarding(onboarding) = &mut state.screen {
        onboarding.storage.mode = cycle_onboarding_save_mode(onboarding.storage.mode, forward);
    }
}

fn submit_onboarding(state: &mut AppState) -> Vec<Effect> {
    let generation = state.workspace_generation.wrapping_add(1);
    let Screen::Onboarding(onboarding) = &mut state.screen else {
        return Vec::new();
    };
    let effects = submit_onboarding_token(onboarding, generation);
    if !effects.is_empty() {
        state.workspace_generation = generation;
    }
    effects
}

fn submit_onboarding_token(onboarding: &mut OnboardingState, generation: u64) -> Vec<Effect> {
    let Ok(token) = BearerToken::parse(&onboarding.token_input) else {
        onboarding.feedback = Some(OnboardingFeedback::Error(
            t!("error.invalid_token").into_owned(),
        ));
        return Vec::new();
    };

    onboarding.feedback = Some(OnboardingFeedback::Verifying);
    vec![Effect::Session(SessionEffect::ConnectWithToken {
        token,
        save_backend: onboarding.target_backend(),
        generation,
    })]
}
