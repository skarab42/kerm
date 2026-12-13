//! Pure-Rust self-update engine for `kerm` binaries.
//!
//! Provides install-origin detection, `GitHub` Releases lookup with `SemVer` comparison,
//! SHA-256 verification, safe `.zip`/`.tar.xz` extraction, atomic binary replacement,
//! and persistent update check state.

pub mod archive;
pub mod download;
pub mod github;
pub mod origin;
pub mod state;
pub mod tasks;
pub mod workflow;

#[cfg(test)]
mod tests;

pub use archive::{
    MAX_ARCHIVE_BYTES, MAX_BINARY_BYTES, extract_binary_from_tar_xz, extract_binary_from_zip,
    install_update_from_bytes, parse_sha256_sum, verify_and_extract_binary, verify_sha256,
};
pub use download::{ReleasePayload, build_update_http_client, download_release_payload};
pub use github::{
    GITHUB_REPO, LATEST_RELEASE_URL, ReleaseInfo, UpdateCheckResult, current_target_triple,
    expected_asset_name, fetch_latest_release, parse_latest_release_json,
    trim_cargo_dist_release_notes, validate_download_url,
};
pub use origin::{
    InstallOrigin, detect_current_install_origin, detect_install_origin, detect_install_origin_with,
};
pub use state::{
    PendingChangelog, UpdateState, current_epoch_secs, load_update_state, record_update_check,
    save_update_state, should_run_passive_check, stage_pending_changelog, take_startup_changelog,
};
pub use tasks::{
    UpdateEvent, format_cli_update_line, run_cli_update_flow, run_cli_update_printed,
    spawn_install_update, spawn_manual_update_check, spawn_passive_update_check,
};
use thiserror::Error;
pub use workflow::{
    CliUpdateResult, UpdateCheckOutcome, check_passive_update_from_env, check_update_from_env,
    check_update_with_origin, download_and_install_staged_with, download_and_install_update,
    install_release_payload, install_staged_release_outcome, run_cli_update_with,
    run_passive_update_check,
};

/// Typed errors returned by self-update operations.
#[derive(Debug, Error)]
pub enum UpdateError {
    /// Current OS/architecture does not have a published prebuilt release archive.
    #[error("self-update is not supported on this target platform")]
    UnsupportedTarget,

    /// A version string could not be parsed as semantic version.
    #[error("invalid semantic version '{raw}'")]
    InvalidVersion {
        /// Raw version string that failed to parse.
        raw: String,
    },

    /// Underlying HTTP transport error.
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),

    /// Remote endpoint returned a non-success HTTP status code.
    #[error("unexpected HTTP status {status} for {url}")]
    HttpStatus {
        /// HTTP status code.
        status: u16,
        /// Target URL (without credentials).
        url: String,
    },

    /// Download or redirect URL failed HTTPS/allowlist validation.
    #[error("rejected download URL '{url}': {reason}")]
    InvalidUrl {
        /// Rejected URL string.
        url: String,
        /// Static validation failure reason.
        reason: &'static str,
    },

    /// Failed to parse JSON from the `GitHub` Releases API.
    #[error("failed to parse GitHub release JSON: {0}")]
    Json(#[from] serde_json::Error),

    /// Expected release asset or checksum file was not found in the `GitHub` release.
    #[error("release '{tag}' does not contain expected asset '{asset}'")]
    AssetNotFound {
        /// Expected asset filename.
        asset: String,
        /// `GitHub` release tag name.
        tag: String,
    },

    /// Checksum document did not contain a valid SHA-256 entry for the target asset.
    #[error("missing SHA-256 checksum entry for '{asset}'")]
    ChecksumMissing {
        /// Expected asset filename.
        asset: String,
    },

    /// Downloaded archive SHA-256 digest did not match the published checksum.
    #[error("SHA-256 checksum mismatch (expected {expected}, got {actual})")]
    ChecksumMismatch {
        /// Expected lowercase hex digest.
        expected: String,
        /// Computed lowercase hex digest.
        actual: String,
    },

    /// Downloaded archive or extracted binary exceeded the safety size limit.
    #[error("payload exceeds maximum allowed size of {max_bytes} bytes")]
    ArchiveTooLarge {
        /// Maximum permitted payload size in bytes.
        max_bytes: usize,
    },

    /// Archive decoding or safety validation failed.
    #[error("invalid release archive: {0}")]
    Archive(String),

    /// Expected binary executable was not found inside the release archive.
    #[error("binary '{binary}' not found in release archive")]
    BinaryNotFound {
        /// Expected binary filename.
        binary: String,
    },

    /// Filesystem or binary replacement I/O error.
    #[error("filesystem error during update: {0}")]
    Io(#[from] std::io::Error),
}
