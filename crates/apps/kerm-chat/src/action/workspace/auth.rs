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
    state.mention_search.clear();
    match &mut state.screen {
        Screen::Onboarding(onboarding) => {
            onboarding.feedback = Some(OnboardingFeedback::Error(reason));
            Vec::new()
        }
        Screen::Chat => {
            let onboarding =
                OnboardingState::with_backend(env_path_display, state.auth_backend, Some(reason));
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
    state.mention_search.clear();
    state.me = None;
    state.servers.clear();
    state.channels.clear();
    state.users.clear();
    state.statuses.clear();
    reset_workspace_channel_state(state);
    state.dismiss_overlay();
    let onboarding = if is_error {
        OnboardingState::with_backend(env_path_display, state.auth_backend, Some(message))
    } else {
        OnboardingState::with_notice(env_path_display, state.auth_backend, message)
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
    use kerm_chat_core::loader::UnreadThreadsTotals;
    use kerm_core::AuthBackend;
    use kerm_tui::ThemePreset;
    use uuid::Uuid;

    use super::{Effect, OnboardingFeedback, SessionEffect, handle_auth_failed, handle_logged_out};
    use crate::state::{AppState, OnboardingSaveMode, OnboardingState, Screen};

    #[test]
    fn handle_logged_out_clears_session_and_sets_info_notice_on_success() {
        let mut state = AppState::new(ThemePreset::Kerm);
        let generation = state.workspace_generation;
        state.active_channel_id = Some(Uuid::from_u128(10));

        let effects = handle_logged_out(
            &mut state,
            generation,
            "Signed out — stored token removed.".to_owned(),
            false,
            "/tmp/.env".to_owned(),
        );

        assert!(effects.contains(&Effect::Session(SessionEffect::StopRealtime)));
        assert_eq!(state.workspace_generation, generation + 1);
        assert!(state.active_channel_id.is_none());
        assert!(state.servers.is_empty());
        assert_eq!(state.channels, []);
        assert!(state.me.is_none());
        assert!(matches!(state.screen, Screen::Onboarding(_)));
        if let Screen::Onboarding(onboarding) = &state.screen {
            assert_eq!(onboarding.env_path_display, "/tmp/.env");
            assert_eq!(
                onboarding.feedback,
                Some(OnboardingFeedback::Info(
                    "Signed out — stored token removed.".to_owned()
                ))
            );
        }
    }

    #[test]
    fn handle_logged_out_sets_error_when_clear_failed() {
        let mut state = AppState::new(ThemePreset::Kerm);
        let generation = state.workspace_generation;

        let _effects = handle_logged_out(
            &mut state,
            generation,
            "Unable to clear stored token: locked".to_owned(),
            true,
            "/tmp/.env".to_owned(),
        );

        assert!(matches!(state.screen, Screen::Onboarding(_)));
        if let Screen::Onboarding(onboarding) = &state.screen {
            assert_eq!(
                onboarding.feedback,
                Some(OnboardingFeedback::Error(
                    "Unable to clear stored token: locked".to_owned()
                ))
            );
        }
    }

    fn empty_snapshot() -> Result<crate::action::WorkspaceSnapshot, serde_json::Error> {
        Ok(crate::action::WorkspaceSnapshot {
            servers: Vec::new(),
            active_server_idx: 0,
            me: serde_json::from_value(serde_json::json!({
                "id": Uuid::from_u128(1),
                "user_id": 1,
                "username": "alice",
                "first_name": "Alice",
                "last_name": "Doe"
            }))?,
            channels: Vec::new(),
            members: Vec::new(),
            categories: Vec::new(),
            category_order: Vec::new(),
            users: Vec::new(),
            statuses: std::collections::HashMap::new(),
            unread_threads_totals: UnreadThreadsTotals::default(),
            drafts: Vec::new(),
            scheduled_posts: Vec::new(),
            flagged_post_ids: std::collections::HashSet::new(),
            custom_emojis: Vec::new(),
            server_commands: Vec::new(),
            reminder_custom_date: true,
            sidebar_categories_limit: None,
            show_unread_section: false,
            hidden_conversations: kerm_chat_core::sidebar::HiddenConversations::default(),
            collapse_previews: false,
            max_post_size: kerm_chat_core::DEFAULT_MAX_POST_SIZE,
            has_image_proxy: false,
            active_conferences: Vec::new(),
        })
    }

    #[test]
    fn auth_backend_propagates_across_login_and_return_to_onboarding()
    -> Result<(), serde_json::Error> {
        // 1. Onboarding(EnvFile) -> Loaded updates auth_backend to Env; LoggedOut still defaults
        // onboarding to KeyringAuto so users migrating from .env get secure storage by default.
        let mut state = AppState::onboarding(ThemePreset::Kerm, "/tmp/.env".to_owned(), None);
        let mut env_ob = OnboardingState::new("/tmp/.env".to_owned(), None);
        env_ob.storage.mode = OnboardingSaveMode::EnvFile;
        state.screen = Screen::Onboarding(Box::new(env_ob));
        let generation = state.workspace_generation;
        let _ = super::super::apply_workspace(&mut state, generation, empty_snapshot()?);
        assert_eq!(state.auth_backend, AuthBackend::Env);
        let generation = state.workspace_generation;
        let _ = handle_logged_out(
            &mut state,
            generation,
            "Signed out".to_owned(),
            false,
            "/tmp/.env".to_owned(),
        );
        assert!(matches!(
            &state.screen,
            Screen::Onboarding(o)
                if o.storage.mode == OnboardingSaveMode::Keyring
                    && !o.storage.strict_keyring
                    && o.target_backend() == Some(AuthBackend::Auto)
        ));

        // 2. Onboarding(SessionOnly) with prior Keyring -> Loaded -> AuthFailed keeps KeyringStrict.
        let mut state2 = AppState::onboarding(ThemePreset::Kerm, "/tmp/.env".to_owned(), None);
        state2.auth_backend = AuthBackend::Keyring;
        let mut ob =
            OnboardingState::with_backend("/tmp/.env".to_owned(), AuthBackend::Keyring, None);
        ob.storage.mode = OnboardingSaveMode::SessionOnly;
        state2.screen = Screen::Onboarding(Box::new(ob));
        let generation = state2.workspace_generation;
        let _ = super::super::apply_workspace(&mut state2, generation, empty_snapshot()?);
        assert_eq!(state2.auth_backend, AuthBackend::Keyring);
        let generation = state2.workspace_generation;
        let _ = handle_auth_failed(
            &mut state2,
            generation,
            "HTTP 401".to_owned(),
            "/tmp/.env".to_owned(),
        );
        assert!(matches!(
            &state2.screen,
            Screen::Onboarding(o)
                if o.storage.mode == OnboardingSaveMode::Keyring
                    && o.storage.strict_keyring
                    && o.target_backend() == Some(AuthBackend::Keyring)
        ));
        Ok(())
    }
}
