//! Keyboard handler for the 2-field API-token onboarding screen.

use kerm_chat_api::BearerToken;
use kerm_tui::{
    ChordEventExt, CommonComposerAction, CommonGlobalAction, CommonKeymapEventExt,
    CommonModalAction, CommonNavAction, DispatchOutcome, event::KeyEvent, is_bare_printable_char,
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
    if matches!(
        common_outcome,
        DispatchOutcome::Pending(_) | DispatchOutcome::Aborted
    ) {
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
    if state.keymap.common.chord.is_pending() || !is_bare_printable_char(key) {
        match state.keymap.common.chord.dispatch_key_pair_probe(
            &state.keymap.common.composer,
            &state.keymap.common.nav,
            key,
            |m, seq| m.probe_filtered(seq, |a| matches!(a, CommonComposerAction::ClearInput)),
        ) {
            DispatchOutcome::Matched(kerm_tui::TwoLayerAction::First(
                CommonComposerAction::ClearInput,
            )) => {
                if let Screen::Onboarding(onboarding) = &mut state.screen {
                    onboarding.token_input.clear();
                    onboarding.clear_feedback();
                }
                return Vec::new();
            }
            DispatchOutcome::Matched(kerm_tui::TwoLayerAction::Second(
                CommonNavAction::Confirm,
            )) => {
                return submit_onboarding(state);
            }
            DispatchOutcome::Matched(kerm_tui::TwoLayerAction::Second(
                CommonNavAction::MoveDown,
            )) => {
                if let Screen::Onboarding(onboarding) = &mut state.screen {
                    onboarding.focus = OnboardingFocus::StorageMode;
                }
                return Vec::new();
            }
            DispatchOutcome::Pending(_) | DispatchOutcome::Aborted => return Vec::new(),
            DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => {}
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
    match state.keymap.common.dispatch_modal_nav_key(key) {
        DispatchOutcome::Matched(
            kerm_tui::TwoLayerAction::First(CommonModalAction::Toggle)
            | kerm_tui::TwoLayerAction::Second(CommonNavAction::MoveDown),
        ) => {
            cycle_save_mode(state, true);
            Vec::new()
        }
        DispatchOutcome::Matched(kerm_tui::TwoLayerAction::Second(CommonNavAction::MoveUp)) => {
            cycle_save_mode(state, false);
            Vec::new()
        }
        DispatchOutcome::Matched(kerm_tui::TwoLayerAction::Second(CommonNavAction::Confirm)) => {
            submit_onboarding(state)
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
