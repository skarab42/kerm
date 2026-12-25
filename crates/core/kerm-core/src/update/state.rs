//! Persistent update check state (`<data_dir>/update-state.json`).

use std::{
    fs, io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use tracing::warn;

use super::{ReleaseInfo, UpdateCheckResult};
use crate::{
    CoreError, UpdateCheckFrequency, env_disable_update_check, fs_security::write_file_atomic,
};

/// Post-update changelog awaiting one-time display on the next launch of `version`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingChangelog {
    /// Target version whose release notes should be displayed once.
    pub version: String,
    /// Markdown release notes body.
    pub body: String,
}

/// Persisted state for background update checks and post-update release notes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateState {
    /// Unix timestamp (seconds) of the last completed update check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_checked_epoch_secs: Option<u64>,
    /// Latest known upstream version string from the last check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_known_version: Option<String>,
    /// Release notes saved right before a self-update to show once after restarting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_changelog: Option<PendingChangelog>,
}

impl UpdateState {
    /// Returns `true` if a background update check should run now given `freq` and `now_epoch_secs`.
    #[must_use]
    pub const fn should_check_now(&self, freq: UpdateCheckFrequency, now_epoch_secs: u64) -> bool {
        let Some(min_interval) = freq.min_interval_secs() else {
            return false;
        };
        let Some(last) = self.last_checked_epoch_secs else {
            return true;
        };
        now_epoch_secs.saturating_sub(last) >= min_interval
    }

    /// Takes and clears [`Self::pending_changelog`] if its version matches `current_version`
    /// (ignoring any optional leading `v`).
    #[must_use]
    pub fn take_pending_changelog_for(
        &mut self,
        current_version: &str,
    ) -> Option<PendingChangelog> {
        let current = normalize_version(current_version);
        let matches = self
            .pending_changelog
            .as_ref()
            .is_some_and(|pending| normalize_version(&pending.version) == current);
        if matches {
            self.pending_changelog.take()
        } else {
            None
        }
    }
}

/// Loads [`UpdateState`] from `path`, returning [`UpdateState::default`] if the file is missing
/// or malformed (logging a warning on read/parse failures).
#[must_use]
pub fn load_update_state(path: &Path) -> UpdateState {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return UpdateState::default(),
        Err(err) => {
            warn!(
                filename = %crate::log_filename(path),
                error = %err,
                "failed to read update-state.json; using defaults"
            );
            return UpdateState::default();
        }
    };
    match serde_json::from_str(&raw) {
        Ok(state) => state,
        Err(err) => {
            warn!(
                filename = %crate::log_filename(path),
                error = %err,
                "malformed update-state.json; using defaults"
            );
            UpdateState::default()
        }
    }
}

/// Atomically persists `state` to `path` as pretty-printed JSON, creating parent directories
/// as needed.
///
/// # Errors
///
/// Returns [`CoreError::Io`] if directory creation or atomic writing fails, or
/// [`CoreError::InvalidInput`] if JSON serialization fails.
pub fn save_update_state(path: &Path, state: &UpdateState) -> Result<(), CoreError> {
    let serialized = serde_json::to_string_pretty(state)
        .map_err(|err| CoreError::invalid_input("update_state", err.to_string()))?;
    write_file_atomic(path, serialized.as_bytes())?;
    Ok(())
}

/// Returns the current wall-clock Unix timestamp in seconds (or `0` if the system clock
/// precedes the Unix epoch).
#[must_use]
pub fn current_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

/// Loads `update-state.json`, pops any pending changelog matching `current_version`, and
/// immediately persists the cleared state so the "What's new" modal appears at most once.
#[must_use]
pub fn take_startup_changelog(
    state_path: &Path,
    current_version: &str,
) -> Option<PendingChangelog> {
    let mut state = load_update_state(state_path);
    let changelog = state.take_pending_changelog_for(current_version)?;
    if let Err(err) = save_update_state(state_path, &state) {
        warn!(
            filename = %crate::log_filename(state_path),
            error = %err,
            "failed to clear pending_changelog in update-state.json"
        );
    }
    Some(changelog)
}

/// Returns `true` when automatic background update checking is enabled (respecting
/// `KERM_NO_UPDATE_CHECK` and `freq`) and the elapsed interval has passed.
#[must_use]
pub fn should_run_passive_check(state_path: &Path, freq: UpdateCheckFrequency) -> bool {
    !env_disable_update_check()
        && load_update_state(state_path).should_check_now(freq, current_epoch_secs())
}

/// Persists the timestamp and latest known version from a completed update check.
pub fn record_update_check(state_path: &Path, result: &UpdateCheckResult) {
    let mut state = load_update_state(state_path);
    state.last_checked_epoch_secs = Some(current_epoch_secs());
    state.latest_known_version = Some(match result {
        UpdateCheckResult::UpToDate { current } => current.clone(),
        UpdateCheckResult::Available { release, .. } => release.version.clone(),
    });
    if let Err(err) = save_update_state(state_path, &state) {
        warn!(
            filename = %crate::log_filename(state_path),
            error = %err,
            "failed to persist update check timestamp in update-state.json"
        );
    }
}

/// Stores `release`'s version and Markdown notes in `update-state.json` so the next launch
/// displays the one-time "What's new" modal.
pub fn stage_pending_changelog(state_path: &Path, release: &ReleaseInfo) {
    let mut state = load_update_state(state_path);
    state.pending_changelog = Some(PendingChangelog {
        version: release.version.clone(),
        body: release.body.clone(),
    });
    if let Err(err) = save_update_state(state_path, &state) {
        warn!(
            filename = %crate::log_filename(state_path),
            error = %err,
            "failed to stage pending_changelog in update-state.json"
        );
    }
}

fn normalize_version(raw: &str) -> &str {
    raw.trim().trim_start_matches('v')
}
