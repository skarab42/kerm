//! Asynchronous kChat conference API loaders and headless `kerm-meet` launch helpers.

use std::{
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
};

use kerm_chat_api::{BearerToken, ChatClient, ConferenceJoin, Subdomain, Url};
use kerm_core::{
    ENV_MEET_JWT, MEET_FLAG_FROM_CHAT, MEET_FLAG_NICK, MEET_FLAG_SUBJECT,
    normalize_meet_display_name,
};
use thiserror::Error;
use tracing::{info, warn};

use super::{LoadError, errors::call_api};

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
    let mut args = vec![MEET_FLAG_FROM_CHAT.to_owned()];
    if let Some(subject) = req
        .subject
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        args.push(format!("{MEET_FLAG_SUBJECT}={subject}"));
    }
    if let Some(nick) = normalize_meet_display_name(req.nick.as_deref()) {
        args.push(format!("{MEET_FLAG_NICK}={nick}"));
    }
    args.push("--".to_owned());
    args.push(req.target.clone());
    args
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
    info!(
        binary = %kerm_core::log_filename(bin),
        "launching kerm-meet child process"
    );
    let status = cmd.status()?;
    if !status.success() {
        warn!(code = ?status.code(), "kerm-meet exited with non-zero status");
        return Err(MeetSpawnError::NonZeroExit(status));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{
        io::Write,
        net::{Shutdown, TcpListener},
        sync::mpsc,
        thread,
    };

    use kerm_chat_api::{BearerToken, ChatClient, HostResolver, Subdomain, Url};

    use super::{
        MeetLaunchRequest, build_kerm_meet_args, cancel_or_decline_conference,
        clean_https_browser_url, start_or_answer_conference,
    };
    use crate::loader::tests::read_http_request;

    fn http_json_response(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    fn spawn_scripted_http(
        responses: Vec<String>,
    ) -> TestResult<(ChatClient, mpsc::Receiver<String>)> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for resp in responses {
                if let Ok((mut stream, _)) = listener.accept() {
                    let raw_req = read_http_request(&mut stream).unwrap_or_default();
                    drop(tx.send(raw_req));
                    drop(stream.write_all(resp.as_bytes()));
                    drop(stream.flush());
                    drop(stream.shutdown(Shutdown::Write));
                }
            }
        });
        let base = Url::parse(&format!("http://{addr}"))?;
        let token = BearerToken::parse("ik_meet_loader_test_token")?;
        let api =
            ChatClient::with_resolver(&token, HostResolver::with_overrides(base.clone(), base))?;
        Ok((api, rx))
    }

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

    #[tokio::test]
    async fn start_or_answer_conference_answers_existing_call_when_present()
    -> Result<(), Box<dyn std::error::Error>> {
        let list_body = r#"[{"id":"call-42","channel_id":"chan-1","url":"https://kmeet.infomaniak.com/existing"}]"#;
        let answer_body = r#"{"id":"call-42","channel_id":"chan-1","url":"https://kmeet.infomaniak.com/existing","jwt":"jwt-existing","name":"Standup"}"#;
        let (api, rx) = spawn_scripted_http(vec![
            http_json_response(list_body),
            http_json_response(answer_body),
        ])?;
        let sub = Subdomain::parse("acme")?;

        let joined = start_or_answer_conference(&api, &sub, "chan-1").await?;
        assert_eq!(joined.id, "call-42");
        assert_eq!(joined.jwt.expose_secret(), "jwt-existing");

        let req1 = rx.recv()?;
        let req2 = rx.recv()?;
        assert!(req1.starts_with("GET /api/v4/conferences HTTP/1.1\r\n"));
        assert!(req2.starts_with("POST /api/v4/conferences/call-42/answer HTTP/1.1\r\n"));
        Ok(())
    }

    #[tokio::test]
    async fn start_or_answer_conference_starts_new_call_when_none_matches()
    -> Result<(), Box<dyn std::error::Error>> {
        let list_body = r#"[{"id":"call-other","channel_id":"chan-other","url":"https://kmeet.infomaniak.com/other"}]"#;
        let start_body = r#"{"id":"call-new","channel_id":"chan-1","url":"https://kmeet.infomaniak.com/new-room","jwt":"jwt-new","name":"General"}"#;
        let (api, rx) = spawn_scripted_http(vec![
            http_json_response(list_body),
            http_json_response(start_body),
        ])?;
        let sub = Subdomain::parse("acme")?;

        let started = start_or_answer_conference(&api, &sub, "chan-1").await?;
        assert_eq!(started.id, "call-new");
        assert_eq!(started.jwt.expose_secret(), "jwt-new");

        let req1 = rx.recv()?;
        let req2 = rx.recv()?;
        assert!(req1.starts_with("GET /api/v4/conferences HTTP/1.1\r\n"));
        assert!(req2.starts_with("POST /api/v4/conferences HTTP/1.1\r\n"));
        Ok(())
    }

    #[tokio::test]
    async fn cancel_or_decline_conference_returns_false_without_matching_call_and_true_when_found()
    -> Result<(), Box<dyn std::error::Error>> {
        let sub = Subdomain::parse("acme")?;

        let (api_none, rx_none) = spawn_scripted_http(vec![http_json_response(
            r#"[{"id":"call-other","channel_id":"chan-other","url":"https://kmeet.infomaniak.com/other"}]"#,
        )])?;
        assert!(!cancel_or_decline_conference(&api_none, &sub, "chan-1", true).await?);
        assert!(
            rx_none
                .recv()?
                .starts_with("GET /api/v4/conferences HTTP/1.1\r\n")
        );
        assert!(rx_none.try_recv().is_err());

        let (api_cancel, rx_cancel) = spawn_scripted_http(vec![
            http_json_response(
                r#"[{"id":"call-7","channel_id":"chan-1","url":"https://kmeet.infomaniak.com/r"}]"#,
            ),
            http_json_response("{}"),
        ])?;
        assert!(cancel_or_decline_conference(&api_cancel, &sub, "chan-1", true).await?);
        assert!(
            rx_cancel
                .recv()?
                .starts_with("GET /api/v4/conferences HTTP/1.1\r\n")
        );
        assert!(
            rx_cancel
                .recv()?
                .starts_with("POST /api/v4/conferences/call-7/cancel HTTP/1.1\r\n")
        );

        let (api_decline, rx_decline) = spawn_scripted_http(vec![
            http_json_response(
                r#"[{"id":"call-8","channel_id":"chan-1","url":"https://kmeet.infomaniak.com/r"}]"#,
            ),
            http_json_response("{}"),
        ])?;
        assert!(cancel_or_decline_conference(&api_decline, &sub, "chan-1", false).await?);
        assert!(
            rx_decline
                .recv()?
                .starts_with("GET /api/v4/conferences HTTP/1.1\r\n")
        );
        assert!(
            rx_decline
                .recv()?
                .starts_with("POST /api/v4/conferences/call-8/decline HTTP/1.1\r\n")
        );
        Ok(())
    }
}
