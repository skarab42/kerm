//! Asynchronous kChat conference API loaders and headless `kerm-meet` launch helpers.

use std::{
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
};

use kerm_chat_api::{BearerToken, ChatClient, ConferenceJoin, Subdomain, Url};
use thiserror::Error;
use tracing::{info, warn};

use super::{LoadError, errors::call_api};

const ENV_MEET_JWT: &str = "KERM_MEET_JWT";

#[cfg(windows)]
const MEET_BINARY_NAME: &str = "kerm-meet.exe";
#[cfg(not(windows))]
const MEET_BINARY_NAME: &str = "kerm-meet";

/// Typed error returned when spawning or awaiting the `kerm-meet` child process fails.
#[derive(Debug, Error)]
pub enum MeetSpawnError {
    /// Failed to spawn or wait on the `kerm-meet` child process.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// `kerm-meet` exited with a non-zero exit status.
    #[error("exit status {0}")]
    NonZeroExit(ExitStatus),
}

/// Launch parameters for spawning `kerm-meet` (or falling back to the system browser).
///
/// `jwt` is stored as a [`BearerToken`] so [`std::fmt::Debug`] never leaks it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeetLaunchRequest {
    /// Target room URL or 10-digit meeting code passed to `kerm-meet`.
    pub target: String,
    /// Ephemeral kMeet JWT passed strictly via `KERM_MEET_JWT` env var (never in CLI args or URL).
    pub jwt: Option<BearerToken>,
    /// Human-readable room/channel title passed via `--subject`.
    pub subject: Option<String>,
    /// Current user display name passed via `--nick`.
    pub nick: Option<String>,
    /// When `true` (`/meet web`), open the clean `https://` URL directly in the system browser.
    pub web_only: bool,
}

/// Lists active conferences on `subdomain` and answers an existing call on `channel_id`,
/// or starts a new conference when none is active.
///
/// # Errors
///
/// Returns [`LoadError`] if listing, answering, or starting the conference fails.
pub async fn start_or_answer_conference(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: &str,
) -> Result<ConferenceJoin, LoadError> {
    let existing = call_api("list_conferences", api.list_conferences(subdomain)).await?;
    if let Some(conf) = existing.into_iter().find(|c| c.channel_id == channel_id) {
        call_api(
            "answer_conference",
            api.answer_conference(subdomain, &conf.id),
        )
        .await
    } else {
        call_api(
            "start_conference",
            api.start_conference(subdomain, channel_id),
        )
        .await
    }
}

/// Cancels (`cancel == true`) or declines (`cancel == false`) an active conference on `channel_id`.
///
/// Returns `Ok(true)` when an active conference was found and updated, or `Ok(false)` when no
/// active conference existed in `channel_id`.
///
/// # Errors
///
/// Returns [`LoadError`] if listing, cancelling, or declining the conference fails.
pub async fn cancel_or_decline_conference(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: &str,
    cancel: bool,
) -> Result<bool, LoadError> {
    let conferences = call_api("list_conferences", api.list_conferences(subdomain)).await?;
    let Some(conf) = conferences.into_iter().find(|c| c.channel_id == channel_id) else {
        return Ok(false);
    };
    if cancel {
        call_api(
            "cancel_conference",
            api.cancel_conference(subdomain, &conf.id),
        )
        .await?;
    } else {
        call_api(
            "decline_conference",
            api.decline_conference(subdomain, &conf.id),
        )
        .await?;
    }
    Ok(true)
}

/// Validates an `https://` URL and strips any `jwt` or `token` query parameters so browser URLs
/// never leak credentials.
#[must_use]
pub fn clean_https_browser_url(raw: &str) -> Option<String> {
    let mut url = Url::parse(raw.trim()).ok()?;
    if url.scheme() != "https" || url.host_str().is_none() {
        return None;
    }
    let filtered: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| !k.eq_ignore_ascii_case("jwt") && !k.eq_ignore_ascii_case("token"))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if filtered.is_empty() {
        url.set_query(None);
    } else {
        let mut pairs = url.query_pairs_mut();
        pairs.clear();
        for (k, v) in filtered {
            pairs.append_pair(&k, &v);
        }
    }
    Some(url.to_string())
}

/// Locates `kerm-meet` as a sibling of the running executable first, then in `PATH`.
#[must_use]
pub fn find_kerm_meet_binary() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join(MEET_BINARY_NAME);
        if sibling.is_file() {
            return Some(sibling);
        }
    }
    let path_var = std::env::var_os("PATH")?;
    std::env::split_paths(&path_var)
        .map(|dir| dir.join(MEET_BINARY_NAME))
        .find(|candidate| candidate.is_file())
}

/// Builds sanitized CLI arguments for spawning `kerm-meet` from a [`MeetLaunchRequest`].
#[must_use]
pub fn build_kerm_meet_args(req: &MeetLaunchRequest) -> Vec<String> {
    let mut args = vec!["--from-chat".to_owned()];
    if let Some(subject) = req
        .subject
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        args.push(format!("--subject={subject}"));
    }
    if let Some(nick) = sanitize_valid_meet_nick(req.nick.as_deref()) {
        args.push(format!("--nick={nick}"));
    }
    args.push("--".to_owned());
    args.push(req.target.clone());
    args
}

fn sanitize_valid_meet_nick(raw: Option<&str>) -> Option<&str> {
    let trimmed = raw?.trim();
    let char_count = trimmed.chars().count();
    ((1..=64).contains(&char_count) && !trimmed.chars().any(char::is_control)).then_some(trimmed)
}

/// Spawns `kerm-meet` synchronously, passing any JWT strictly via `KERM_MEET_JWT`.
///
/// # Errors
///
/// Returns [`MeetSpawnError`] if the child process fails to spawn or exits non-zero.
pub fn spawn_kerm_meet_blocking(bin: &Path, req: &MeetLaunchRequest) -> Result<(), MeetSpawnError> {
    let mut cmd = Command::new(bin);
    cmd.args(build_kerm_meet_args(req));
    if let Some(jwt) = &req.jwt {
        cmd.env(ENV_MEET_JWT, jwt.expose_secret());
    } else {
        cmd.env_remove(ENV_MEET_JWT);
    }
    info!(binary = %bin.display(), "launching kerm-meet child process");
    let status = cmd.status()?;
    if !status.success() {
        warn!(code = ?status.code(), "kerm-meet exited with non-zero status");
        return Err(MeetSpawnError::NonZeroExit(status));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{MeetLaunchRequest, build_kerm_meet_args, clean_https_browser_url};

    #[test]
    fn clean_https_browser_url_strips_jwt_and_rejects_non_https() {
        assert_eq!(
            clean_https_browser_url("https://kmeet.infomaniak.com/room-1?jwt=secret&foo=bar")
                .as_deref(),
            Some("https://kmeet.infomaniak.com/room-1?foo=bar")
        );
        assert_eq!(
            clean_https_browser_url("https://kmeet.infomaniak.com/room-1?token=secret").as_deref(),
            Some("https://kmeet.infomaniak.com/room-1")
        );
        assert_eq!(
            clean_https_browser_url("http://kmeet.infomaniak.com/room-1"),
            None
        );
        assert_eq!(clean_https_browser_url("file:///etc/passwd"), None);
    }

    #[test]
    fn build_kerm_meet_args_guards_leading_hyphens_and_invalid_nicks() {
        let req = MeetLaunchRequest {
            target: "-1234567890".to_owned(),
            jwt: None,
            subject: Some("-ops".to_owned()),
            nick: Some("  Alice  ".to_owned()),
            web_only: false,
        };
        assert_eq!(
            build_kerm_meet_args(&req),
            vec![
                "--from-chat",
                "--subject=-ops",
                "--nick=Alice",
                "--",
                "-1234567890"
            ]
        );

        let too_long = "a".repeat(65);
        for bad_nick in [too_long.as_str(), "bad\x07nick", "   "] {
            let bad = MeetLaunchRequest {
                nick: Some(bad_nick.to_owned()),
                ..req.clone()
            };
            let args = build_kerm_meet_args(&bad);
            assert!(
                !args.iter().any(|a| a.starts_with("--nick=")),
                "must drop invalid nick {bad_nick:?}, got {args:?}"
            );
        }
    }
}
