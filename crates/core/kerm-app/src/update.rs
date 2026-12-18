//! UI-agnostic self-update state machine shared across all `kerm` frontends.

use kerm_core::{
    InstallOrigin, ReleaseInfo, UpdateCheckFrequency, UpdateCheckOutcome, UpdateEvent,
};

use crate::text::sanitize_display_text;

/// Active phase of the interactive `/update` workflow (UI-agnostic, no scroll/layout state).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdatePhase {
    /// Checking `GitHub` Releases for a newer version.
    Checking,
    /// Current binary is already on the latest published release.
    UpToDate {
        /// Currently running version string (without leading `v`).
        current: String,
    },
    /// A newer release is available.
    Available {
        /// Currently running version string (without leading `v`).
        current: String,
        /// Resolved release metadata and Markdown release notes.
        release: Box<ReleaseInfo>,
        /// Detected installation origin (controls self-update vs. managed hint).
        origin: InstallOrigin,
    },
    /// Downloading, verifying, and replacing the binary in place.
    Installing {
        /// Target version being installed (without leading `v`).
        target_version: String,
    },
    /// Binary replacement completed; user must restart to run the new version.
    Installed {
        /// Newly installed version string (without leading `v`).
        version: String,
    },
    /// Checking or installing failed with a user-facing error message.
    Error {
        /// Sanitized error summary shown to the user.
        message: String,
    },
}

impl UpdatePhase {
    /// Returns `true` while an asynchronous operation (`Checking` or `Installing`) is in flight.
    #[must_use]
    pub const fn is_busy(&self) -> bool {
        matches!(self, Self::Checking | Self::Installing { .. })
    }

    /// Returns `true` when an available release can be installed in place.
    #[must_use]
    pub const fn can_install(&self) -> bool {
        matches!(self, Self::Available { origin, .. } if origin.can_self_update())
    }

    /// Transitions from [`Self::Available`] into [`Self::Installing`] and returns the cloned
    /// [`ReleaseInfo`] to install.
    pub fn begin_install(&mut self) -> Option<Box<ReleaseInfo>> {
        let Self::Available { release, .. } = self else {
            return None;
        };
        let cloned = release.clone();
        *self = Self::Installing {
            target_version: cloned.version.clone(),
        };
        Some(cloned)
    }
}

/// Formats a compact status-strip update badge (`↑ vX.Y.Z`) with display sanitization.
#[must_use]
pub fn format_update_badge(version: &str) -> String {
    format!("↑ v{}", sanitize_display_text(version))
}

/// Applies an async [`UpdateEvent`] to `available_version`, returning the next [`UpdatePhase`]
/// when the event produces a phase transition.
pub fn apply_update_event(
    freq: UpdateCheckFrequency,
    available_version: &mut Option<String>,
    event: UpdateEvent,
) -> Option<UpdatePhase> {
    match event {
        UpdateEvent::PassiveAvailable(version) => {
            if freq != UpdateCheckFrequency::Off {
                *available_version = Some(version);
            }
            None
        }
        UpdateEvent::CheckCompleted(result) => {
            Some(apply_update_check_outcome(available_version, result))
        }
        UpdateEvent::InstallCompleted(result) => {
            Some(apply_update_install_outcome(available_version, result))
        }
    }
}

/// Applies a completed manual update check outcome to `available_version` and returns the next
/// [`UpdatePhase`].
pub fn apply_update_check_outcome(
    available_version: &mut Option<String>,
    result: Result<UpdateCheckOutcome, String>,
) -> UpdatePhase {
    match result {
        Ok(UpdateCheckOutcome::UpToDate { current }) => {
            *available_version = None;
            UpdatePhase::UpToDate { current }
        }
        Ok(UpdateCheckOutcome::Available {
            current,
            release,
            origin,
        }) => {
            *available_version = Some(release.version.clone());
            UpdatePhase::Available {
                current,
                release,
                origin,
            }
        }
        Err(message) => UpdatePhase::Error { message },
    }
}

/// Applies a completed in-place update installation outcome to `available_version` and returns
/// the next [`UpdatePhase`].
pub fn apply_update_install_outcome(
    available_version: &mut Option<String>,
    result: Result<String, String>,
) -> UpdatePhase {
    match result {
        Ok(version) => {
            *available_version = None;
            UpdatePhase::Installed { version }
        }
        Err(message) => UpdatePhase::Error { message },
    }
}
