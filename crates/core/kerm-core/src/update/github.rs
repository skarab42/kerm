//! `GitHub` Releases API lookup, target asset resolution, and download URL validation.

use reqwest::header::{ACCEPT, USER_AGENT};
use semver::Version;
use serde::Deserialize;
use url::Url;

use super::UpdateError;

/// Canonical `GitHub` repository (`owner/name`) for `kerm` releases.
pub const GITHUB_REPO: &str = "skarab42/kerm";

/// `GitHub` Releases API endpoint for the latest published release.
pub const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/skarab42/kerm/releases/latest";

/// Maximum permitted `GitHub` `/releases/latest` JSON payload size (`2 MiB`).
const MAX_RELEASE_JSON_BYTES: usize = 2 * 1024 * 1024;

/// Strict host allowlist for release metadata, archives, and checksum downloads.
const ALLOWED_DOWNLOAD_HOSTS: &[&str] = &[
    "github.com",
    "api.github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
];

/// Metadata for an available `GitHub` release matching the current binary and target platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    /// Normalized semantic version (without leading `v`).
    pub version: String,
    /// Original `GitHub` release tag name (e.g. `v0.2.0`).
    pub tag_name: String,
    /// Human-facing `GitHub` release page URL.
    pub html_url: String,
    /// Release notes Markdown body.
    pub body: String,
    /// Expected archive asset filename for this binary and target.
    pub asset_name: String,
    /// Validated HTTPS download URL for the release archive.
    pub asset_url: String,
    /// Validated HTTPS download URL for the SHA-256 checksum file.
    pub checksum_url: String,
}

/// Result of checking `GitHub` Releases against the currently running version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckResult {
    /// The running binary is already up to date (or no newer eligible release exists).
    UpToDate {
        /// Normalized version of the currently running binary.
        current: String,
    },
    /// A newer release is available for download.
    Available {
        /// Normalized version of the currently running binary.
        current: String,
        /// Resolved release metadata and asset URLs.
        release: ReleaseInfo,
    },
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

/// Returns the supported release target triple for the current compile-time platform, if any.
#[must_use]
pub const fn current_target_triple() -> Option<&'static str> {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        Some("x86_64-pc-windows-msvc")
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        Some("aarch64-apple-darwin")
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        Some("x86_64-unknown-linux-gnu")
    }
    #[cfg(not(any(
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "linux", target_arch = "x86_64"),
    )))]
    {
        None
    }
}

/// Builds the expected `cargo-dist` archive filename for `app_name` and `target`.
#[must_use]
pub fn expected_asset_name(app_name: &str, target: &str) -> String {
    if target.contains("windows") {
        format!("{app_name}-{target}.zip")
    } else {
        format!("{app_name}-{target}.tar.xz")
    }
}

/// Strips `cargo-dist` installer boilerplate sections from a `GitHub` release body,
/// preserving only the human-written release notes.
///
/// Stops at the first heading starting with `# kerm-`, `## Install `, or `## Download `.
/// Falls back to `body.trim()` if stripping would leave an empty string.
#[must_use]
pub fn trim_cargo_dist_release_notes(body: &str) -> String {
    let mut kept = Vec::new();
    for line in body.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("# kerm-")
            || trimmed.starts_with("## Install ")
            || trimmed.starts_with("## Download ")
        {
            break;
        }
        kept.push(line);
    }
    let joined = kept.join("\n");
    let trimmed = joined.trim();
    if trimmed.is_empty() {
        body.trim().to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Validates that `raw` is an `https://` URL pointing to an allowlisted `GitHub` host
/// with no embedded credentials.
///
/// # Errors
///
/// Returns [`UpdateError::InvalidUrl`] if parsing fails, the scheme is not `https`,
/// credentials are embedded, or the host is not allowlisted.
pub fn validate_download_url(raw: &str) -> Result<(), UpdateError> {
    let parsed = Url::parse(raw).map_err(|_| UpdateError::InvalidUrl {
        url: raw.to_owned(),
        reason: "malformed URL",
    })?;
    if parsed.scheme() != "https" {
        return Err(UpdateError::InvalidUrl {
            url: raw.to_owned(),
            reason: "scheme must be https",
        });
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(UpdateError::InvalidUrl {
            url: raw.to_owned(),
            reason: "embedded credentials are not allowed",
        });
    }
    let Some(host) = parsed.host_str() else {
        return Err(UpdateError::InvalidUrl {
            url: raw.to_owned(),
            reason: "missing host",
        });
    };
    if !ALLOWED_DOWNLOAD_HOSTS
        .iter()
        .any(|allowed| host.eq_ignore_ascii_case(allowed))
    {
        return Err(UpdateError::InvalidUrl {
            url: raw.to_owned(),
            reason: "host is not an allowlisted GitHub domain",
        });
    }
    Ok(())
}

/// Parses a `GitHub` `/releases/latest` JSON payload and resolves whether an update is available.
///
/// Pre-releases are ignored unless `current_version` is itself a pre-release.
///
/// # Errors
///
/// Returns [`UpdateError`] if versions or JSON are invalid, expected assets are missing,
/// or asset URLs fail [`validate_download_url`].
pub fn parse_latest_release_json(
    json: &str,
    app_name: &str,
    current_version: &str,
    target: &str,
) -> Result<UpdateCheckResult, UpdateError> {
    let current = parse_semver(current_version)?;
    let release: GitHubRelease = serde_json::from_str(json)?;
    if release.draft || (release.prerelease && current.pre.is_empty()) {
        return Ok(UpdateCheckResult::UpToDate {
            current: current.to_string(),
        });
    }
    let latest = parse_semver(&release.tag_name)?;
    if (!latest.pre.is_empty() && current.pre.is_empty()) || latest <= current {
        return Ok(UpdateCheckResult::UpToDate {
            current: current.to_string(),
        });
    }
    let info = resolve_release_info(release, &latest, app_name, target)?;
    Ok(UpdateCheckResult::Available {
        current: current.to_string(),
        release: info,
    })
}

/// Queries `GitHub` Releases for the latest version of `app_name` and compares it with `current_version`.
///
/// # Errors
///
/// Returns [`UpdateError`] on unsupported target platforms, transport/status failures,
/// malformed release JSON, or missing/untrusted release assets.
pub async fn fetch_latest_release(
    client: &reqwest::Client,
    app_name: &str,
    current_version: &str,
) -> Result<UpdateCheckResult, UpdateError> {
    validate_download_url(LATEST_RELEASE_URL)?;
    fetch_latest_release_from_url(
        client,
        LATEST_RELEASE_URL,
        app_name,
        current_version,
        MAX_RELEASE_JSON_BYTES,
    )
    .await
}

pub(super) async fn fetch_latest_release_from_url(
    client: &reqwest::Client,
    url: &str,
    app_name: &str,
    current_version: &str,
    max_bytes: usize,
) -> Result<UpdateCheckResult, UpdateError> {
    let target = current_target_triple().ok_or(UpdateError::UnsupportedTarget)?;
    let mut response = client
        .get(url)
        .header(USER_AGENT, format!("{app_name}/{current_version}"))
        .header(ACCEPT, "application/vnd.github+json")
        .send()
        .await?;
    let status = response.status();
    if !status.is_success() {
        return Err(UpdateError::HttpStatus {
            status: status.as_u16(),
            url: url.to_owned(),
        });
    }
    let bytes = super::download::collect_response_bytes(&mut response, max_bytes).await?;
    let body = String::from_utf8(bytes)
        .map_err(|err| UpdateError::Archive(format!("GitHub release JSON is not UTF-8: {err}")))?;
    parse_latest_release_json(&body, app_name, current_version, target)
}

fn parse_semver(raw: &str) -> Result<Version, UpdateError> {
    let trimmed = raw.trim().trim_start_matches('v');
    Version::parse(trimmed).map_err(|_| UpdateError::InvalidVersion {
        raw: raw.to_owned(),
    })
}

fn resolve_release_info(
    release: GitHubRelease,
    latest: &Version,
    app_name: &str,
    target: &str,
) -> Result<ReleaseInfo, UpdateError> {
    let asset_name = expected_asset_name(app_name, target);
    let asset_url =
        find_asset_url(&release.assets, &asset_name).ok_or_else(|| UpdateError::AssetNotFound {
            asset: asset_name.clone(),
            tag: release.tag_name.clone(),
        })?;
    let per_asset_checksum = format!("{asset_name}.sha256");
    let checksum_url = find_asset_url(&release.assets, &per_asset_checksum)
        .or_else(|| find_asset_url(&release.assets, "sha256.sum"))
        .ok_or_else(|| UpdateError::AssetNotFound {
            asset: per_asset_checksum,
            tag: release.tag_name.clone(),
        })?;
    validate_download_url(&asset_url)?;
    validate_download_url(&checksum_url)?;
    Ok(ReleaseInfo {
        version: latest.to_string(),
        tag_name: release.tag_name,
        html_url: release.html_url,
        body: trim_cargo_dist_release_notes(release.body.as_deref().unwrap_or("")),
        asset_name,
        asset_url,
        checksum_url,
    })
}

fn find_asset_url(assets: &[GitHubAsset], expected_name: &str) -> Option<String> {
    assets
        .iter()
        .find_map(|asset| (asset.name == expected_name).then(|| asset.browser_download_url.clone()))
}
