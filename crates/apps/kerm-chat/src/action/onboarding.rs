//! Keyboard handler for the API-token onboarding screen.

use crossterm::event::KeyEvent;
use kerm_chat_api::BearerToken;
use kerm_tui::{
    CommonGlobalAction, CommonModalAction, CommonNavAction, DispatchOutcome, is_bare_printable_char,
};
use rust_i18n::t;

use super::{Effect, SessionEffect};
use crate::state::{AppState, OnboardingFeedback, OnboardingState, Screen};

pub(super) fn handle_onboarding_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    if !matches!(&state.screen, Screen::Onboarding(o) if !o.verifying)
        || matches!(common_outcome, DispatchOutcome::Pending(_))
    {
        return Vec::new();
    }
    if let Some(effects) = dispatch_onboarding_shortcut(state, key, common_outcome) {
        return effects;
    }
    if let Screen::Onboarding(onboarding) = &mut state.screen
        && kerm_tui::apply_line_key(&mut onboarding.token_input, key)
    {
        onboarding.clear_feedback();
    }
    Vec::new()
}

fn dispatch_onboarding_shortcut(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Option<Vec<Effect>> {
    if matches!(
        common_outcome,
        DispatchOutcome::Matched(CommonGlobalAction::FocusNext | CommonGlobalAction::FocusPrev)
    ) {
        toggle_save_token(state);
        return Some(Vec::new());
    }
    match state.keymap.common.modal.dispatch(key) {
        DispatchOutcome::Matched(CommonModalAction::Toggle) => {
            toggle_save_token(state);
            return Some(Vec::new());
        }
        DispatchOutcome::Pending(_) => return Some(Vec::new()),
        DispatchOutcome::Unmatched | DispatchOutcome::Matched(_) => {}
    }
    if !state.keymap.common.nav.is_pending() && is_bare_printable_char(key) {
        return None;
    }
    match state.keymap.common.nav.dispatch(key) {
        DispatchOutcome::Matched(CommonNavAction::Confirm) => Some(submit_onboarding(state)),
        DispatchOutcome::Pending(_) => Some(Vec::new()),
        _ => None,
    }
}

fn toggle_save_token(state: &mut AppState) {
    if let Screen::Onboarding(onboarding) = &mut state.screen {
        onboarding.save_token = !onboarding.save_token;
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

    onboarding.verifying = true;
    onboarding.clear_feedback();
    vec![Effect::Session(SessionEffect::ConnectWithToken {
        token,
        save_token: onboarding.save_token,
        generation,
    })]
}
