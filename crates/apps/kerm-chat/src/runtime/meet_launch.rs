//! `kerm-meet` binary discovery, browser URL sanitization, and TUI suspend/resume handoff.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use crossterm::event::EventStream;
use kerm_chat_api::Url;
use kerm_chat_core::attachments::open_target_in_os;
use kerm_tui::TerminalSession;
use rust_i18n::t;
use tracing::{info, warn};

use crate::action::{Action, Effect, MeetAction, MeetEffect, MeetLaunchRequest};

const ENV_MEET_JWT: &str = "KERM_MEET_JWT";

#[cfg(windows)]
const MEET_BINARY_NAME: &str = "kerm-meet.exe";
#[cfg(not(windows))]
const MEET_BINARY_NAME: &str = "kerm-meet";

/// Extracts the first [`MeetEffect::Launch`] from `effects` so the runtime loop can suspend
/// the TUI before spawning `kerm-meet`.
pub(super) fn extract_meet_launch(
    effects: Vec<Effect>,
) -> (Vec<Effect>, Option<MeetLaunchRequest>) {
    let mut launch = None;
    let remaining = effects
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Meet(MeetEffect::Launch(req)) if launch.is_none() => {
                launch = Some(req);
                None
            }
            other => Some(other),
        })
        .collect();
    (remaining, launch)
}

/// Validates an `https://` URL and strips any `jwt` or `token` query parameters so browser URLs
/// never leak credentials.
#[must_use]
pub(crate) fn clean_https_browser_url(raw: &str) -> Option<String> {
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

/// Locates `kerm-meet` as a sibling of the running `kerm-chat` binary first, then in `PATH`.
#[must_use]
pub(crate) fn find_kerm_meet_binary() -> Option<PathBuf> {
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

/// Clears any active HD preview and runs [`run_meet_launch_or_fallback`] from the main loop.
pub(super) async fn launch_from_loop(
    session: &mut TerminalSession,
    events: &mut Option<EventStream>,
    hd: &mut super::HdPreviewCache,
    ctx: (kerm_tui::GraphicsProtocol, u64),
    req: MeetLaunchRequest,
) -> Action {
    let (protocol, generation) = ctx;
    hd.clear_if_deactivated(&mut std::io::stdout(), protocol, false);
    run_meet_launch_or_fallback(session, events, generation, req).await
}

/// Suspends the TUI (dropping `EventStream` first so stdin is never stolen), spawns `kerm-meet`,
/// resumes the TUI, or falls back to opening the clean `https://` URL in the system browser.
pub(super) async fn run_meet_launch_or_fallback(
    session: &mut TerminalSession,
    events: &mut Option<EventStream>,
    generation: u64,
    req: MeetLaunchRequest,
) -> Action {
    if req.web_only {
        return open_clean_url_in_browser(generation, &req.target, false);
    }
    let Some(bin) = find_kerm_meet_binary() else {
        if clean_https_browser_url(&req.target).is_some() {
            return open_clean_url_in_browser(generation, &req.target, true);
        }
        return Action::Meet(MeetAction::Notice {
            generation,
            is_error: true,
            message: t!("meet.missing_for_code").into_owned(),
        });
    };

    // Drop crossterm's EventStream BEFORE suspending and spawning kerm-meet so the parent
    // never steals stdin keys from the child TUI.
    *events = None;
    if let Err(err) = session.suspend() {
        warn!(error = %err, "failed to suspend terminal before launching kerm-meet");
        *events = Some(EventStream::new());
        return Action::Meet(MeetAction::Exited {
            error: Some(t!("meet.launch_failed", detail = err.to_string()).into_owned()),
        });
    }

    let spawn_result = tokio::task::spawn_blocking(move || spawn_kerm_meet_blocking(&bin, &req))
        .await
        .unwrap_or_else(|err| Err(err.to_string()));

    if let Err(err) = session.resume() {
        warn!(error = %err, "failed to resume terminal after kerm-meet exited");
    }
    *events = Some(EventStream::new());

    Action::Meet(MeetAction::Exited {
        error: spawn_result
            .err()
            .map(|detail| t!("meet.launch_failed", detail = detail).into_owned()),
    })
}

fn build_kerm_meet_args(req: &MeetLaunchRequest) -> Vec<String> {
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

fn spawn_kerm_meet_blocking(bin: &Path, req: &MeetLaunchRequest) -> Result<(), String> {
    let mut cmd = Command::new(bin);
    cmd.args(build_kerm_meet_args(req));
    if let Some(jwt) = &req.jwt {
        cmd.env(ENV_MEET_JWT, jwt.expose_secret());
    } else {
        cmd.env_remove(ENV_MEET_JWT);
    }
    info!(binary = %bin.display(), "launching kerm-meet child process");
    let status = cmd.status().map_err(|err| err.to_string())?;
    if !status.success() {
        warn!(code = ?status.code(), "kerm-meet exited with non-zero status");
        return Err(format!("exit status {status}"));
    }
    Ok(())
}

fn open_clean_url_in_browser(generation: u64, raw_url: &str, is_fallback: bool) -> Action {
    let Some(clean) = clean_https_browser_url(raw_url) else {
        return Action::Meet(MeetAction::Notice {
            generation,
            is_error: true,
            message: t!("meet.invalid_url").into_owned(),
        });
    };
    match open_target_in_os(&clean) {
        Ok(()) => Action::Meet(MeetAction::Notice {
            generation,
            is_error: false,
            message: if is_fallback {
                t!("meet.fallback_browser").into_owned()
            } else {
                t!("meet.opened_web").into_owned()
            },
        }),
        Err(err) => Action::Meet(MeetAction::Notice {
            generation,
            is_error: true,
            message: crate::i18n::format_file_save_error(&err),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::{build_kerm_meet_args, clean_https_browser_url};
    use crate::action::MeetLaunchRequest;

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
