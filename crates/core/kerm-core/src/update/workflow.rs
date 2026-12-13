//! High-level update check, CLI `--update`, and staged in-place install workflows.

use std::{future::Future, path::Path};

use tracing::{debug, warn};

use super::{
    InstallOrigin, ReleaseInfo, ReleasePayload, UpdateCheckResult, UpdateError,
    build_update_http_client, detect_current_install_origin, download_release_payload,
    fetch_latest_release, install_update_from_bytes, record_update_check, stage_pending_changelog,
};

/// Resolved outcome of a manual or CLI update check including installation origin detection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckOutcome {
    /// Currently running binary is already on the latest published release.
    UpToDate {
        /// Normalized version string of the running binary.
        current: String,
    },
    /// A newer release is available, paired with the detected installation origin.
    Available {
        /// Normalized version string of the running binary.
        current: String,
        /// Resolved release metadata and Markdown release notes.
        release: Box<ReleaseInfo>,
        /// Detected installation method of the running executable.
        origin: InstallOrigin,
    },
}

/// Terminal outcome of a `--update` CLI invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliUpdateResult {
    /// Currently running binary is already up to date.
    UpToDate {
        /// Normalized version string of the running binary.
        current: String,
    },
    /// A newer release is available, but this install is managed externally.
    Managed {
        /// Currently running version string.
        current: String,
        /// Latest available version string.
        latest: String,
        /// Detected external installation origin.
        origin: InstallOrigin,
    },
    /// Binary replacement succeeded; user should restart to run `version`.
    Installed {
        /// Newly installed version string.
        version: String,
    },
}

/// Queries `GitHub` Releases, records the check timestamp in `state_path`, and resolves the
/// current executable's [`InstallOrigin`] when a newer release is available.
///
/// # Errors
///
/// Returns [`UpdateError`] if the `GitHub` Releases lookup or asset validation fails.
pub async fn check_update_with_origin(
    client: &reqwest::Client,
    app_name: &str,
    current_version: &str,
    state_path: &Path,
) -> Result<UpdateCheckOutcome, UpdateError> {
    let result = fetch_latest_release(client, app_name, current_version).await?;
    record_update_check(state_path, &result);
    match result {
        UpdateCheckResult::UpToDate { current } => Ok(UpdateCheckOutcome::UpToDate { current }),
        UpdateCheckResult::Available { current, release } => {
            let origin = detect_current_install_origin(app_name);
            Ok(UpdateCheckOutcome::Available {
                current,
                release: Box::new(release),
                origin,
            })
        }
    }
}

/// Runs a silent background update check, persisting `last_checked_epoch_secs` and returning
/// `Some(version)` if a newer release is available. Network and API errors are logged at debug
/// level and suppressed.
pub async fn run_passive_update_check(
    client: &reqwest::Client,
    app_name: &str,
    current_version: &str,
    state_path: &Path,
) -> Option<String> {
    match fetch_latest_release(client, app_name, current_version).await {
        Ok(result) => {
            record_update_check(state_path, &result);
            match result {
                UpdateCheckResult::Available { release, .. } => Some(release.version),
                UpdateCheckResult::UpToDate { .. } => None,
            }
        }
        Err(err) => {
            debug!(error = %err, "passive background update check failed");
            None
        }
    }
}

/// Runs the full `--update` CLI flow and stages `pending_changelog` after install succeeds.
///
/// Checks `GitHub` Releases, detects installation origin, downloads the release payload, and
/// delegates blocking replacement to `run_install`.
///
/// # Errors
///
/// Returns [`UpdateError`] if HTTP client setup, release lookup, download, or install fails.
pub async fn run_cli_update_with<F, Fut>(
    app_name: &str,
    current_version: &str,
    state_path: &Path,
    on_downloading: impl FnOnce(&ReleaseInfo),
    run_install: F,
) -> Result<CliUpdateResult, UpdateError>
where
    F: FnOnce(ReleasePayload) -> Fut,
    Fut: Future<Output = Result<(), UpdateError>>,
{
    let client = build_update_http_client(app_name, current_version)?;
    let (current, release, origin) =
        match check_update_with_origin(&client, app_name, current_version, state_path).await? {
            UpdateCheckOutcome::UpToDate { current } => {
                return Ok(CliUpdateResult::UpToDate { current });
            }
            UpdateCheckOutcome::Available {
                current,
                release,
                origin,
            } => (current, release, origin),
        };
    if !origin.can_self_update() {
        return Ok(CliUpdateResult::Managed {
            current,
            latest: release.version,
            origin,
        });
    }
    on_downloading(&release);
    let payload = download_release_payload(&client, app_name, current_version, &release).await?;
    install_payload_and_stage(payload, &release, state_path, run_install).await?;
    Ok(CliUpdateResult::Installed {
        version: release.version,
    })
}

/// Builds the update HTTP client and runs [`check_update_with_origin`].
///
/// # Errors
///
/// Returns [`UpdateError`] if client creation or release lookup fails.
pub async fn check_update_from_env(
    app_name: &str,
    current_version: &str,
    state_path: &Path,
) -> Result<UpdateCheckOutcome, UpdateError> {
    let client = build_update_http_client(app_name, current_version)?;
    check_update_with_origin(&client, app_name, current_version, state_path).await
}

/// Builds the update HTTP client and runs [`run_passive_update_check`], logging client errors.
pub async fn check_passive_update_from_env(
    app_name: &str,
    current_version: &str,
    state_path: &Path,
) -> Option<String> {
    let client = match build_update_http_client(app_name, current_version) {
        Ok(client) => client,
        Err(err) => {
            debug!(error = %err, "failed to construct HTTP client for passive update check");
            return None;
        }
    };
    run_passive_update_check(&client, app_name, current_version, state_path).await
}

/// Verifies, extracts, and installs a previously downloaded [`ReleasePayload`] over the current
/// executable.
///
/// # Errors
///
/// Returns [`UpdateError`] if checksum verification, extraction, or binary replacement fails.
pub fn install_release_payload(
    payload: &ReleasePayload,
    app_name: &str,
) -> Result<(), UpdateError> {
    install_update_from_bytes(
        &payload.archive_bytes,
        &payload.asset_name,
        &payload.checksum_text,
        app_name,
    )
}

/// Downloads and installs `release` via `run_install`, staging `pending_changelog` only after
/// installation succeeds, and returns `Ok(version)` or a logged error string.
///
/// # Errors
///
/// Returns `Err(String)` with a sanitized message if HTTP client construction, download,
/// checksum verification, extraction, or binary replacement fails.
pub async fn install_staged_release_outcome<F, Fut>(
    app_name: &str,
    current_version: &str,
    release: &ReleaseInfo,
    state_path: &Path,
    run_install: F,
) -> Result<String, String>
where
    F: FnOnce(ReleasePayload) -> Fut,
    Fut: Future<Output = Result<(), UpdateError>>,
{
    let version = release.version.clone();
    download_and_install_staged_with(app_name, current_version, release, state_path, run_install)
        .await
        .map(|()| version)
        .map_err(|err| {
            warn!(app = app_name, error = %err, "in-app self-update failed");
            err.to_string()
        })
}

/// Builds the update HTTP client, downloads `release`, delegates installation to `run_install`
/// (e.g. `tokio::task::spawn_blocking`), and stages `pending_changelog` only after install succeeds.
///
/// # Errors
///
/// Returns [`UpdateError`] if client creation, download, or installation fails.
pub async fn download_and_install_staged_with<F, Fut>(
    app_name: &str,
    current_version: &str,
    release: &ReleaseInfo,
    state_path: &Path,
    run_install: F,
) -> Result<(), UpdateError>
where
    F: FnOnce(ReleasePayload) -> Fut,
    Fut: Future<Output = Result<(), UpdateError>>,
{
    let client = build_update_http_client(app_name, current_version)?;
    let payload = download_release_payload(&client, app_name, current_version, release).await?;
    install_payload_and_stage(payload, release, state_path, run_install).await
}

/// Runs `run_install` and stages `pending_changelog` in `state_path` only if installation succeeds.
pub(crate) async fn install_payload_and_stage<F, Fut>(
    payload: ReleasePayload,
    release: &ReleaseInfo,
    state_path: &Path,
    run_install: F,
) -> Result<(), UpdateError>
where
    F: FnOnce(ReleasePayload) -> Fut,
    Fut: Future<Output = Result<(), UpdateError>>,
{
    run_install(payload).await?;
    stage_pending_changelog(state_path, release);
    Ok(())
}

/// Downloads, verifies, extracts, and atomically installs `release` over the current binary.
///
/// # Errors
///
/// Returns [`UpdateError`] if download, checksum verification, extraction, or replacement fails.
pub async fn download_and_install_update(
    client: &reqwest::Client,
    app_name: &str,
    current_version: &str,
    release: &ReleaseInfo,
) -> Result<(), UpdateError> {
    let payload = download_release_payload(client, app_name, current_version, release).await?;
    install_update_from_bytes(
        &payload.archive_bytes,
        &payload.asset_name,
        &payload.checksum_text,
        app_name,
    )
}
