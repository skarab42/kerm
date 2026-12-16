//! Onboarding screen state, storage mode cycling, and feedback types.

use std::fmt;

use kerm_core::AuthBackend;

/// Status feedback displayed below the onboarding form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnboardingFeedback {
    /// Live token verification request is in flight.
    Verifying,
    /// Informational notice (e.g. post-logout confirmation).
    Info(String),
    /// Actionable error message (e.g. invalid token or auth failure).
    Error(String),
}

/// Active focus target on the 2-field onboarding form.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OnboardingFocus {
    /// API token text input box.
    #[default]
    TokenInput,
    /// 3-option token storage radio group.
    StorageMode,
}

impl OnboardingFocus {
    /// Switches focus between [`Self::TokenInput`] and [`Self::StorageMode`].
    #[must_use]
    pub const fn toggle(self) -> Self {
        if matches!(self, Self::TokenInput) {
            Self::StorageMode
        } else {
            Self::TokenInput
        }
    }
}

/// Storage mode chosen on the onboarding screen (cycled with `↑`/`↓`/`Space` when focused).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardingSaveMode {
    /// Save in OS keyring (`auto`, or strict `keyring` when `strict_keyring` is set).
    Keyring,
    /// Save in `<config_dir>/kerm/.env` (`[auth] backend = "env"`).
    EnvFile,
    /// Keep token in memory for this session only without persisting.
    SessionOnly,
}

impl OnboardingSaveMode {
    /// Cycles forward (`↓`/`Space`) or backward (`↑`) across the 3 radio modes.
    #[must_use]
    pub const fn cycle(self, forward: bool) -> Self {
        match (self, forward) {
            (Self::Keyring, true) | (Self::SessionOnly, false) => Self::EnvFile,
            (Self::EnvFile, true) | (Self::Keyring, false) => Self::SessionOnly,
            (Self::SessionOnly, true) | (Self::EnvFile, false) => Self::Keyring,
        }
    }
}

/// Selected onboarding storage mode together with whether strict OS keyring is configured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OnboardingStorage {
    /// Selected persistence radio option.
    pub mode: OnboardingSaveMode,
    /// Whether `[auth] backend = "keyring"` (strict mode) is configured.
    pub strict_keyring: bool,
}

impl OnboardingStorage {
    /// Seeds storage selection from `backend`, always pre-selecting OS keyring.
    #[must_use]
    pub const fn from_backend(backend: AuthBackend) -> Self {
        Self {
            mode: OnboardingSaveMode::Keyring,
            strict_keyring: matches!(backend, AuthBackend::Keyring),
        }
    }

    /// Returns the [`AuthBackend`] to persist when saving is enabled, or `None` for session-only.
    #[must_use]
    pub const fn target_backend(self) -> Option<AuthBackend> {
        match self.mode {
            OnboardingSaveMode::Keyring if self.strict_keyring => Some(AuthBackend::Keyring),
            OnboardingSaveMode::Keyring => Some(AuthBackend::Auto),
            OnboardingSaveMode::EnvFile => Some(AuthBackend::Env),
            OnboardingSaveMode::SessionOnly => None,
        }
    }
}

/// Interactive onboarding state when no valid token is configured yet.
#[derive(Clone)]
pub struct OnboardingState {
    /// Raw API token entered by the user (redacted in `Debug`).
    pub token_input: String,
    /// Selected token storage backend options.
    pub storage: OnboardingStorage,
    /// Currently focused form field.
    pub focus: OnboardingFocus,
    /// Optional status/error feedback displayed below the form.
    pub feedback: Option<OnboardingFeedback>,
    /// Display path of the `.env` fallback file.
    pub env_path_display: String,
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
    pub fn new(env_path_display: String, initial_error: Option<String>) -> Self {
        Self::with_backend(env_path_display, AuthBackend::Auto, initial_error)
    }

    /// Creates an initial onboarding screen seeded from `backend`.
    ///
    /// Always pre-selects OS keyring so users migrating from `.env` default to secure storage,
    /// while preserving strict `keyring` mode when `[auth] backend = "keyring"` is configured.
    #[must_use]
    pub fn with_backend(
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
    pub fn with_notice(env_path_display: String, backend: AuthBackend, notice: String) -> Self {
        let mut state = Self::with_backend(env_path_display, backend, None);
        state.feedback = Some(OnboardingFeedback::Info(notice));
        state
    }

    /// Returns `true` while live token verification is in flight.
    #[must_use]
    pub const fn is_verifying(&self) -> bool {
        matches!(self.feedback, Some(OnboardingFeedback::Verifying))
    }

    /// Returns the [`AuthBackend`] to persist when saving is enabled, or `None` for session-only.
    #[must_use]
    pub const fn target_backend(&self) -> Option<AuthBackend> {
        self.storage.target_backend()
    }

    /// Clears any displayed error or informational feedback banner.
    pub fn clear_feedback(&mut self) {
        self.feedback = None;
    }
}
