//! Bounded HTTPS download of release archives and checksum files with allowlisted redirects.

use std::time::Duration;

use reqwest::header::{LOCATION, USER_AGENT};

use super::{MAX_ARCHIVE_BYTES, ReleaseInfo, UpdateError, validate_download_url};
use crate::build_http_client;

/// Default HTTP timeout for update metadata and release archive downloads.
const UPDATE_HTTP_TIMEOUT: Duration = Duration::from_secs(60);

/// Maximum permitted checksum document size (`64 KiB`).
const MAX_CHECKSUM_BYTES: usize = 64 * 1024;

/// Maximum number of allowlisted HTTPS redirects followed during download.
const MAX_REDIRECTS: usize = 5;

/// Downloaded release archive bytes paired with its checksum text for offline verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleasePayload {
    /// Raw archive bytes (`.zip` or `.tar.xz`).
    pub archive_bytes: Vec<u8>,
    /// Archive filename (used to select checksum entry and extractor).
    pub asset_name: String,
    /// Raw checksum document text (`.sha256` or `sha256.sum`).
    pub checksum_text: String,
}

/// Builds a TLS-hardened HTTP client configured for `GitHub` Releases checks and archive downloads.
///
/// # Errors
///
/// Returns [`UpdateError::Http`] if client construction fails.
pub fn build_update_http_client(
    app_name: &str,
    current_version: &str,
) -> Result<reqwest::Client, UpdateError> {
    let user_agent = format!("{app_name}/{current_version}");
    match build_http_client(&user_agent, UPDATE_HTTP_TIMEOUT) {
        Ok(client) => Ok(client),
        Err(crate::CoreError::Http(err)) => Err(UpdateError::Http(err)),
        Err(other) => Err(UpdateError::Archive(other.to_string())),
    }
}

/// Downloads the release archive and checksum document from allowlisted `GitHub` HTTPS URLs.
///
/// Callers can subsequently pass the returned [`ReleasePayload`] to
/// [`super::install_update_from_bytes`] on a blocking thread pool.
///
/// # Errors
///
/// Returns [`UpdateError`] if URLs fail validation, redirects leave allowlisted hosts,
/// HTTP requests fail, or payload size limits are exceeded.
pub async fn download_release_payload(
    client: &reqwest::Client,
    app_name: &str,
    current_version: &str,
    release: &ReleaseInfo,
) -> Result<ReleasePayload, UpdateError> {
    validate_download_url(&release.asset_url)?;
    validate_download_url(&release.checksum_url)?;
    let user_agent = format!("{app_name}/{current_version}");
    let checksum_bytes = download_url_bytes(
        client,
        &release.checksum_url,
        &user_agent,
        MAX_CHECKSUM_BYTES,
    )
    .await?;
    let checksum_text = String::from_utf8(checksum_bytes)
        .map_err(|err| UpdateError::Archive(format!("checksum file is not UTF-8: {err}")))?;
    let archive_bytes =
        download_url_bytes(client, &release.asset_url, &user_agent, MAX_ARCHIVE_BYTES).await?;
    Ok(ReleasePayload {
        archive_bytes,
        asset_name: release.asset_name.clone(),
        checksum_text,
    })
}

async fn download_url_bytes(
    client: &reqwest::Client,
    initial_url: &str,
    user_agent: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, UpdateError> {
    download_url_bytes_with(
        client,
        initial_url,
        user_agent,
        max_bytes,
        validate_download_url,
    )
    .await
}

pub(super) async fn download_url_bytes_with<F>(
    client: &reqwest::Client,
    initial_url: &str,
    user_agent: &str,
    max_bytes: usize,
    validate_url: F,
) -> Result<Vec<u8>, UpdateError>
where
    F: Fn(&str) -> Result<(), UpdateError>,
{
    let mut current_url = initial_url.to_owned();
    for _ in 0..=MAX_REDIRECTS {
        validate_url(&current_url)?;
        let mut response = client
            .get(&current_url)
            .header(USER_AGENT, user_agent)
            .send()
            .await?;
        let status = response.status();
        if status.is_redirection() {
            current_url = next_redirect_url(&current_url, response.headers())?;
            continue;
        }
        if !status.is_success() {
            return Err(UpdateError::HttpStatus {
                status: status.as_u16(),
                url: current_url,
            });
        }
        return collect_response_bytes(&mut response, max_bytes).await;
    }
    Err(UpdateError::InvalidUrl {
        url: current_url,
        reason: "too many redirects",
    })
}

pub(super) fn next_redirect_url(
    current_url: &str,
    headers: &reqwest::header::HeaderMap,
) -> Result<String, UpdateError> {
    let location = headers
        .get(LOCATION)
        .and_then(|val| val.to_str().ok())
        .ok_or_else(|| UpdateError::InvalidUrl {
            url: current_url.to_owned(),
            reason: "redirect missing valid Location header",
        })?;
    let base = url::Url::parse(current_url).map_err(|_| UpdateError::InvalidUrl {
        url: current_url.to_owned(),
        reason: "malformed base URL",
    })?;
    let resolved = base.join(location).map_err(|_| UpdateError::InvalidUrl {
        url: location.to_owned(),
        reason: "malformed redirect Location URL",
    })?;
    Ok(resolved.into())
}

pub(super) async fn collect_response_bytes(
    response: &mut reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, UpdateError> {
    if let Some(len) = response.content_length()
        && usize::try_from(len).map_or(true, |n| n > max_bytes)
    {
        return Err(UpdateError::ArchiveTooLarge { max_bytes });
    }
    let mut out = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if out.len().saturating_add(chunk.len()) > max_bytes {
            return Err(UpdateError::ArchiveTooLarge { max_bytes });
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}
