//! Auth failure and `/logout` onboarding transitions.

use super::reset_workspace_channel_state;
use crate::{
    action::{Effect, SessionEffect, notify::clear_window_title},
    state::{AppState, LoadStatus, OnboardingFeedback, OnboardingState, Screen},
};

pub(crate) fn handle_auth_failed(
    state: &mut AppState,
    generation: u64,
    reason: String,
    env_path_display: String,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    state.load_status = LoadStatus::Ready;
    state.next_workspace_generation();
    match &mut state.screen {
        Screen::Onboarding(onboarding) => {
            onboarding.verifying = false;
            onboarding.feedback = Some(OnboardingFeedback::Error(reason));
            Vec::new()
        }
        Screen::Chat => {
            let onboarding = OnboardingState::new(env_path_display, Some(reason));
            transition_to_onboarding(state, onboarding)
        }
    }
}

pub(crate) fn handle_logged_out(
    state: &mut AppState,
    generation: u64,
    message: String,
    is_error: bool,
    env_path_display: String,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    state.load_status = LoadStatus::Ready;
    state.next_workspace_generation();
    state.me = None;
    state.servers.clear();
    state.channels.clear();
    state.users.clear();
    state.statuses.clear();
    reset_workspace_channel_state(state);
    state.dismiss_overlay();
    let onboarding = if is_error {
        OnboardingState::new(env_path_display, Some(message))
    } else {
        OnboardingState::with_notice(env_path_display, message)
    };
    transition_to_onboarding(state, onboarding)
}

fn transition_to_onboarding(state: &mut AppState, onboarding: OnboardingState) -> Vec<Effect> {
    state.isolate_input_history();
    state.channel_entries.clear();
    state.screen = Screen::Onboarding(Box::new(onboarding));
    let mut effects = vec![Effect::Session(SessionEffect::StopRealtime)];
    if let Some(title_effect) = clear_window_title(state) {
        effects.push(title_effect);
    }
    effects
}

#[cfg(test)]
mod tests {
    use kerm_tui::ThemePreset;
    use uuid::Uuid;

    use super::{Effect, SessionEffect, handle_logged_out};
    use crate::state::{AppState, Screen};

    #[test]
    fn handle_logged_out_clears_session_and_sets_info_notice_on_success() {
        let mut state = AppState::new(ThemePreset::Charm);
        let generation = state.workspace_generation;
        state.active_channel_id = Some(Uuid::from_u128(10));

        let effects = handle_logged_out(
            &mut state,
            generation,
            "Signed out — stored token removed.".to_owned(),
            false,
            "OS keyring".to_owned(),
        );

        assert!(effects.contains(&Effect::Session(SessionEffect::StopRealtime)));
        assert_eq!(state.workspace_generation, generation + 1);
        assert!(state.active_channel_id.is_none());
        assert!(state.servers.is_empty());
        assert!(state.channels.is_empty());
        assert!(state.me.is_none());
        assert!(matches!(state.screen, Screen::Onboarding(_)));
        if let Screen::Onboarding(onboarding) = &state.screen {
            assert_eq!(onboarding.env_path_display, "OS keyring");
            assert_eq!(
                onboarding.feedback,
                Some(super::OnboardingFeedback::Info(
                    "Signed out — stored token removed.".to_owned()
                ))
            );
        }
    }

    #[test]
    fn handle_logged_out_sets_error_when_clear_failed() {
        let mut state = AppState::new(ThemePreset::Charm);
        let generation = state.workspace_generation;

        let _effects = handle_logged_out(
            &mut state,
            generation,
            "Unable to clear stored token: locked".to_owned(),
            true,
            "OS keyring".to_owned(),
        );

        if let Screen::Onboarding(onboarding) = &state.screen {
            assert_eq!(
                onboarding.feedback,
                Some(super::OnboardingFeedback::Error(
                    "Unable to clear stored token: locked".to_owned()
                ))
            );
        }
    }
}
