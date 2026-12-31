//! Runtime session bootstrap: initial auth token check, preferences hydration, and update check.

use kerm_chat_api::{BearerToken, ChatClient};
use kerm_chat_core::{
    config::{ConfigStore, UserConfig},
    onboarding::OnboardingStorage,
};
use kerm_tui::{KeymapRegistry, ThemePreset, ThemeRegistry, TuiPreferences};
use rust_i18n::t;
use tokio::sync::mpsc;
use tracing::warn;

use super::{
    ACTION_CHANNEL_CAPACITY, EndpointOverrides, context::RuntimeContext,
    session_effects::spawn_workspace_load,
};
use crate::{
    action::Action,
    state::{AppState, MouseCapture, MutedVisibility},
};

pub(super) fn init_runtime_session(
    store: ConfigStore,
    (user_config, tui_prefs): (UserConfig, TuiPreferences),
    (theme_registry, keymap_registry): (ThemeRegistry, KeymapRegistry),
    initial_token: Option<&str>,
    endpoints: EndpointOverrides,
) -> (AppState, RuntimeContext, mpsc::Receiver<Action>) {
    let env_display = store.env_path().display().to_string();
    let (tx, rx) = mpsc::channel::<Action>(ACTION_CHANNEL_CAPACITY);
    let (mut state, api) = build_initial_state(
        &env_display,
        initial_token,
        user_config.workspace.clone(),
        &endpoints,
        &tx,
    );
    state.auth_backend = user_config.auth.backend;
    if let crate::state::Screen::Onboarding(onboarding) = &mut state.screen {
        onboarding.storage = OnboardingStorage::from_backend(user_config.auth.backend);
    }
    state.theme_registry = theme_registry;
    state.theme_auto = user_config.ui.theme_auto;
    state.reduced_motion = user_config.ui.reduced_motion;
    hydrate_terminal_capabilities(&mut state);
    state.apply_theme_name(&user_config.ui.theme);
    state.mouse_capture = MouseCapture::from_bool(tui_prefs.mouse_capture);
    state.keymap_registry = keymap_registry;
    state.apply_keymap_name(&tui_prefs.keymap);
    state.notifications = user_config.notifications;
    state.code_line_numbers = user_config.code_line_numbers;
    if user_config.hide_muted {
        state.muted_visibility = MutedVisibility::Hidden;
    }
    state.seed_command_history(store.load_command_history(crate::command::is_persistable_command));
    state.update_check = user_config.ui.update_check;
    if !endpoints.is_overridden() {
        init_update_checks(&store, &mut state, &user_config, &tx);
    }
    let ctx = RuntimeContext::new(
        (api, endpoints),
        store,
        (user_config, tui_prefs),
        tx,
        state.notify_caps,
    );
    (state, ctx, rx)
}

fn init_update_checks(
    store: &ConfigStore,
    state: &mut AppState,
    user_config: &UserConfig,
    tx: &mpsc::Sender<Action>,
) {
    let update_state_path = kerm_tui::UiConfigStore::kerm_paths(store).update_state_path();
    if let Some(changelog) =
        kerm_core::update::take_startup_changelog(&update_state_path, env!("CARGO_PKG_VERSION"))
    {
        state.open_overlay(crate::state::Overlay::WhatsNew(
            kerm_tui::WhatsNewModalState::new(changelog.version, changelog.body),
        ));
    }
    kerm_core::update::spawn_passive_update_check(
        ("kerm-chat", env!("CARGO_PKG_VERSION")),
        update_state_path,
        user_config.ui.update_check,
        tx.clone(),
        |ev| Action::Workspace(crate::action::WorkspaceAction::Update(ev)),
    );
}

#[cfg(not(test))]
fn hydrate_terminal_capabilities(state: &mut AppState) {
    let caps = kerm_tui::TerminalCapabilities::detect(state.reduced_motion);
    (state.theme.monochrome, state.reduced_motion) = (caps.monochrome, caps.reduced_motion);
    (
        state.graphics_protocol,
        state.osc8_hyperlinks,
        state.notify_caps,
    ) = (
        caps.graphics_protocol,
        caps.osc8_hyperlinks,
        caps.notify_caps,
    );
}

#[cfg(test)]
const fn hydrate_terminal_capabilities(_state: &mut AppState) {}

fn build_initial_state(
    env_display: &str,
    initial_token: Option<&str>,
    preferred_workspace: Option<String>,
    endpoints: &EndpointOverrides,
    tx: &mpsc::Sender<Action>,
) -> (AppState, Option<ChatClient>) {
    let default_preset = ThemePreset::default();
    let Some(raw) = initial_token else {
        return (
            AppState::onboarding(default_preset, env_display.to_owned(), None),
            None,
        );
    };

    BearerToken::parse(raw)
        .map_err(kerm_chat_api::ApiError::from)
        .and_then(|token| endpoints.build_chat_client(&token))
        .map_or_else(
            |err| {
                warn!(error = ?err, "failed to initialize kChat client from stored token");
                let msg = match err {
                    kerm_chat_api::ApiError::InvalidInput { .. } => {
                        t!("error.invalid_token").into_owned()
                    }
                    other => other.to_string(),
                };
                (
                    AppState::onboarding(default_preset, env_display.to_owned(), Some(msg)),
                    None,
                )
            },
            |api| {
                let state = AppState::new(default_preset);
                spawn_workspace_load(
                    api.clone(),
                    preferred_workspace,
                    env_display.to_owned(),
                    state.workspace_generation,
                    tx.clone(),
                );
                (state, Some(api))
            },
        )
}
