//! TUI suspend/resume handoff and browser fallback for `kerm-meet`.

use kerm_chat_core::{
    attachments::open_target_in_os,
    loader::{clean_https_browser_url, find_kerm_meet_binary, spawn_kerm_meet_blocking},
};
use kerm_tui::{TerminalSession, event::EventStream};
use rust_i18n::t;
use tracing::warn;

use crate::action::{Action, Effect, MeetAction, MeetEffect, MeetLaunchRequest};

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

/// Clears any active HD preview and runs [`run_meet_launch_or_fallback`] from the main loop.
#[expect(
    clippy::future_not_send,
    reason = "termina 0.3 EventStream filter lacks + Send + Sync; TUI loop runs on main thread"
)]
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
#[expect(
    clippy::future_not_send,
    reason = "termina 0.3 EventStream filter lacks + Send + Sync; TUI loop runs on main thread"
)]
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

    // Drop termina's EventStream BEFORE suspending and spawning kerm-meet so the parent
    // never steals stdin keys from the child TUI.
    *events = None;
    if let Err(err) = session.suspend() {
        warn!(error = %err, "failed to suspend terminal before launching kerm-meet");
        *events = Some(session.event_stream());
        return Action::Meet(MeetAction::Exited {
            error: Some(t!("meet.launch_failed", detail = err.to_string()).into_owned()),
        });
    }

    let spawn_result = tokio::task::spawn_blocking(move || spawn_kerm_meet_blocking(&bin, &req))
        .await
        .map_or_else(
            |err| Err(err.to_string()),
            |res| res.map_err(|err| err.to_string()),
        );

    if let Err(err) = session.resume() {
        warn!(error = %err, "failed to resume terminal after kerm-meet exited");
    }
    *events = Some(session.event_stream());

    Action::Meet(MeetAction::Exited {
        error: spawn_result
            .err()
            .map(|detail| t!("meet.launch_failed", detail = detail).into_owned()),
    })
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
            message: crate::i18n::format_file_save_error(&err, None),
        }),
    }
}
