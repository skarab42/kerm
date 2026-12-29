//! Keyboard handler for the 2-field API-token onboarding screen.

use kerm_chat_api::BearerToken;
use kerm_tui::{
    CommonComposerAction, CommonGlobalAction, CommonModalAction, CommonNavAction, DispatchOutcome,
    event::KeyEvent, is_bare_printable_char,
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
        state.keymap.reset_pending();
        return Vec::new();
    }
    match focus {
        OnboardingFocus::TokenInput => handle_token_input_key(state, key),
        OnboardingFocus::StorageMode => handle_storage_mode_key(state, key),
    }
}

fn handle_token_input_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let non_printable = !is_bare_printable_char(key);
    if !state.keymap.common.nav.is_pending()
        && (state.keymap.common.composer.is_pending() || non_printable)
    {
        let was_pending = state.keymap.common.composer.is_pending();
        match state.keymap.common.composer.dispatch(key) {
            DispatchOutcome::Matched(CommonComposerAction::ClearInput) => {
                if let Screen::Onboarding(onboarding) = &mut state.screen {
                    onboarding.token_input.clear();
                    onboarding.clear_feedback();
                }
                return Vec::new();
            }
            DispatchOutcome::Pending(_) => return Vec::new(),
            DispatchOutcome::Unmatched if was_pending => return Vec::new(),
            DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => {}
        }
    }
    if state.keymap.common.nav.is_pending() || non_printable {
        let was_pending = state.keymap.common.nav.is_pending();
        match state.keymap.common.nav.dispatch(key) {
            DispatchOutcome::Matched(CommonNavAction::Confirm) => return submit_onboarding(state),
            DispatchOutcome::Matched(CommonNavAction::MoveDown) => {
                if let Screen::Onboarding(onboarding) = &mut state.screen {
                    onboarding.focus = OnboardingFocus::StorageMode;
                }
                return Vec::new();
            }
            DispatchOutcome::Pending(_) => return Vec::new(),
            DispatchOutcome::Unmatched if was_pending => return Vec::new(),
            _ => {}
        }
    }
    if let Screen::Onboarding(onboarding) = &mut state.screen
        && kerm_tui::apply_line_key(&mut onboarding.token_input, key)
    {
        onboarding.clear_feedback();
    }
    Vec::new()
}

fn handle_storage_mode_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if !state.keymap.common.nav.is_pending() {
        let modal_was_pending = state.keymap.common.modal.is_pending();
        match state.keymap.common.modal.dispatch(key) {
            DispatchOutcome::Matched(CommonModalAction::Toggle) => {
                cycle_save_mode(state, true);
                return Vec::new();
            }
            DispatchOutcome::Pending(_) => return Vec::new(),
            DispatchOutcome::Unmatched if modal_was_pending => return Vec::new(),
            DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => {}
        }
    }
    match state.keymap.common.nav.dispatch(key) {
        DispatchOutcome::Matched(CommonNavAction::Confirm) => submit_onboarding(state),
        DispatchOutcome::Matched(CommonNavAction::MoveDown) => {
            cycle_save_mode(state, true);
            Vec::new()
        }
        DispatchOutcome::Matched(CommonNavAction::MoveUp) => {
            cycle_save_mode(state, false);
            Vec::new()
        }
        _ => Vec::new(),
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
