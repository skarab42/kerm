//! UI-agnostic onboarding storage selection and feedback types.

use kerm_core::AuthBackend;

/// Status feedback displayed during onboarding verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnboardingFeedback {
    /// Live token verification request is in flight.
    Verifying,
    /// Informational notice (e.g. post-logout confirmation).
    Info(String),
    /// Actionable error message (e.g. invalid token or auth failure).
    Error(String),
}

/// Storage mode chosen during onboarding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardingSaveMode {
    /// Save in OS keyring (`auto`, or strict `keyring` when `strict_keyring` is set).
    Keyring,
    /// Save in `<config_dir>/kerm/.env` (`[auth] backend = "env"`).
    EnvFile,
    /// Keep token in memory for this session only without persisting.
    SessionOnly,
}

/// Selected onboarding storage mode together with whether strict OS keyring is configured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OnboardingStorage {
    /// Selected persistence mode.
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
