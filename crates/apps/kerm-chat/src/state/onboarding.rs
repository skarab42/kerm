//! TUI onboarding screen state, focus target, and storage-mode radio cycling.

use std::fmt;

pub(crate) use kerm_chat_core::onboarding::{
    OnboardingFeedback, OnboardingSaveMode, OnboardingStorage,
};
use kerm_core::AuthBackend;

/// Top-level screen in the `kerm-chat` TUI.
#[derive(Debug, Clone)]
pub(crate) enum Screen {
    /// Token onboarding / sign-in screen.
    Onboarding(Box<OnboardingState>),
    /// Main authenticated chat workspace screen.
    Chat,
}

/// Active focus target on the 2-field onboarding form.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum OnboardingFocus {
    /// API token text input box.
    #[default]
    TokenInput,
    /// 3-option token storage radio group.
    StorageMode,
}

impl OnboardingFocus {
    /// Switches focus between [`Self::TokenInput`] and [`Self::StorageMode`].
    #[must_use]
    pub(crate) const fn toggle(self) -> Self {
        if matches!(self, Self::TokenInput) {
            Self::StorageMode
        } else {
            Self::TokenInput
        }
    }
}

/// Cycles forward (`↓`/`Space`) or backward (`↑`) across the 3 onboarding storage radio modes.
#[must_use]
pub(crate) const fn cycle_onboarding_save_mode(
    mode: OnboardingSaveMode,
    forward: bool,
) -> OnboardingSaveMode {
    match (mode, forward) {
        (OnboardingSaveMode::Keyring, true) | (OnboardingSaveMode::SessionOnly, false) => {
            OnboardingSaveMode::EnvFile
        }
        (OnboardingSaveMode::EnvFile, true) | (OnboardingSaveMode::Keyring, false) => {
            OnboardingSaveMode::SessionOnly
        }
        (OnboardingSaveMode::SessionOnly, true) | (OnboardingSaveMode::EnvFile, false) => {
            OnboardingSaveMode::Keyring
        }
    }
}

/// Interactive onboarding state when no valid token is configured yet.
#[derive(Clone)]
pub(crate) struct OnboardingState {
    /// Raw API token entered by the user (redacted in `Debug`).
    pub(crate) token_input: String,
    /// Selected token storage backend options.
    pub(crate) storage: OnboardingStorage,
    /// Currently focused form field.
    pub(crate) focus: OnboardingFocus,
    /// Optional status/error feedback displayed below the form.
    pub(crate) feedback: Option<OnboardingFeedback>,
    /// Display path of the `.env` fallback file.
    pub(crate) env_path_display: String,
}

impl fmt::Debug for OnboardingState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OnboardingState")
            .field("token_input", &"[REDACTED]")
            .field("storage", &self.storage)
            .field("focus", &self.focus)
            .field("feedback", &self.feedback)
            .field("env_path_display", &self.env_path_display)
            .finish()
    }
}

impl OnboardingState {
    /// Creates an initial onboarding screen using [`AuthBackend::Auto`].
    #[must_use]
    pub(crate) fn new(env_path_display: String, initial_error: Option<String>) -> Self {
        Self::with_backend(env_path_display, AuthBackend::Auto, initial_error)
    }

    /// Creates an initial onboarding screen seeded from `backend`.
    ///
    /// Always pre-selects OS keyring so users migrating from `.env` default to secure storage,
    /// while preserving strict `keyring` mode when `[auth] backend = "keyring"` is configured.
    #[must_use]
    pub(crate) fn with_backend(
        env_path_display: String,
        backend: AuthBackend,
        initial_error: Option<String>,
    ) -> Self {
        Self {
            token_input: String::new(),
            storage: OnboardingStorage::from_backend(backend),
            focus: OnboardingFocus::TokenInput,
            feedback: initial_error.map(OnboardingFeedback::Error),
            env_path_display,
        }
    }

    /// Creates an onboarding screen with an informational notice (e.g. post-logout confirmation).
    #[must_use]
    pub(crate) fn with_notice(
        env_path_display: String,
        backend: AuthBackend,
        notice: String,
    ) -> Self {
        let mut state = Self::with_backend(env_path_display, backend, None);
        state.feedback = Some(OnboardingFeedback::Info(notice));
        state
    }

    /// Returns `true` while live token verification is in flight.
    #[must_use]
    pub(crate) const fn is_verifying(&self) -> bool {
        matches!(self.feedback, Some(OnboardingFeedback::Verifying))
    }

    /// Returns the [`AuthBackend`] to persist when saving is enabled, or `None` for session-only.
    #[must_use]
    pub(crate) const fn target_backend(&self) -> Option<AuthBackend> {
        self.storage.target_backend()
    }

    /// Clears any displayed error or informational feedback banner.
    pub(crate) fn clear_feedback(&mut self) {
        self.feedback = None;
    }
}
