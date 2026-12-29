//! Async TEA runtime loop connecting terminal events, `kchat-api`, `kchat-realtime`, and Ratatui.

mod ack_tasks;
mod api_tasks;
#[cfg(test)]
mod bookmark_tests;
mod bootstrap;
mod category_tasks;
#[cfg(test)]
mod category_tests;
mod channel_info_tasks;
mod channel_lifecycle_tasks;
mod config_effects;
mod context;
mod dm_tasks;
mod draft_tasks;
#[cfg(test)]
mod draft_tests;
mod edit_history_tasks;
mod effects;
mod endpoints;
mod error_map;
mod hd_preview;
mod mark_all_read_task;
#[cfg(test)]
mod mark_all_read_tests;
mod media_tasks;
mod meet_launch;
mod meet_tasks;
#[cfg(test)]
mod mention_search_tests;
mod move_thread_tasks;
mod mutation_tasks;
mod pin_tasks;
#[cfg(test)]
mod pin_tests;
mod refresh_tasks;
mod reminder_tasks;
mod render_fix;
mod scheduled_tasks;
#[cfg(test)]
mod scheduled_tests;
mod search_tasks;
mod session_effects;
#[cfg(test)]
mod tests;
mod thread_tasks;
mod transfer_tasks;

use std::io::stdout;

use color_eyre::Result;
use futures_util::StreamExt;
use kerm_chat_core::config::{ConfigStore, UserConfig};
use kerm_tui::{
    KeymapRegistry, TerminalEvent, TerminalSession, ThemeRegistry, TuiPreferences,
    drain_wheel_burst,
    event::{EventStream, MouseEventKind},
    wheel_scroll_direction,
};
use tokio::sync::mpsc;
use tracing::info;

#[cfg(test)]
pub(crate) use self::edit_history_tasks::format_edit_history_restore_error;
pub(crate) use self::endpoints::{EndpointOverrides, parse_cli_endpoints};
#[cfg(test)]
pub(crate) use self::move_thread_tasks::format_move_thread_error;
#[cfg(test)]
use self::render_fix::collect_chat_line_tails;
use self::{
    bootstrap::init_runtime_session,
    context::{RealtimeHandle, RuntimeContext, UiTickTimer},
    effects::dispatch_effects,
    error_map::{
        auth_failed_action, load_error_to_action, load_error_to_action_with, unauthorized_action,
    },
    hd_preview::{HdPreviewCache, flush_hd_preview, is_hd_preview_active},
    media_tasks::PreviewFrameTimer,
    render_fix::{collect_frame_fixes, encode_osc8_overlays, flush_osc8_overlays},
};
use crate::{
    action::{Action, Effect, MediaAction, MeetLaunchRequest, reduce},
    state::AppState,
    ui,
};

const ACTION_CHANNEL_CAPACITY: usize = 64;
const REALTIME_CHANNEL_CAPACITY: usize = 64;

enum LoopEvent {
    Action(Action),
    Redraw,
    HdFrameReady,
    Ignore,
}

/// Runs the interactive TUI event loop (starting on onboarding if no valid token is available).
#[expect(
    clippy::future_not_send,
    reason = "termina 0.3 EventStream filter lacks + Send + Sync; TUI loop runs on main thread"
)]
pub(crate) async fn run(
    store: ConfigStore,
    (user_config, tui_prefs): (UserConfig, TuiPreferences),
    registries: (ThemeRegistry, KeymapRegistry),
    initial_token: Option<String>,
    endpoints: EndpointOverrides,
) -> Result<()> {
    let mut session = TerminalSession::enter_with_options(kerm_tui::TerminalOptions {
        mouse_capture: tui_prefs.mouse_capture,
        reduced_motion: kerm_tui::resolve_reduced_motion(
            user_config.ui.reduced_motion,
            kerm_tui::reduced_motion(),
        ),
    })?;
    let (state, ctx, rx) = init_runtime_session(
        store,
        (user_config, tui_prefs),
        registries,
        initial_token.as_deref(),
        endpoints,
    );
    run_loop(&mut session, state, ctx, rx).await
}

#[expect(
    clippy::future_not_send,
    reason = "termina 0.3 EventStream filter lacks + Send + Sync; TUI loop runs on main thread"
)]
async fn run_loop(
    session: &mut TerminalSession,
    mut state: AppState,
    mut ctx: RuntimeContext,
    mut rx: mpsc::Receiver<Action>,
) -> Result<()> {
    let mut events = Some(session.event_stream());
    let mut tick = UiTickTimer::with_period(kerm_tui::UI_TICK_INTERVAL);
    let (mut needs_redraw, mut force_full_repaint) = (true, false);
    let mut preview = PreviewLoop::default();
    let mut pending_event: Option<LoopEvent> = None;

    while !state.should_quit {
        let hd_now = is_hd_preview_active(&state);
        if preview
            .hd
            .clear_if_deactivated(&mut stdout(), state.graphics_protocol, hd_now)
        {
            (force_full_repaint, needs_redraw) = (true, true);
        }
        if needs_redraw {
            draw_frame(session, &mut state, force_full_repaint, &mut preview.hd)?;
            preview.hd.was_active = hd_now;
            (force_full_repaint, needs_redraw) = (false, false);
        }
        let next = if let Some(ev) = pending_event.take() {
            ev
        } else {
            let interval = tick.sync(state.needs_tick());
            preview.frame_timer.sync(state.animated_preview_frame());
            let ev_stream = events.get_or_insert_with(|| session.event_stream());
            next_ui_event(&mut rx, ev_stream, interval, &mut state, &mut preview).await
        };
        let (next_pending, next_full, next_draw) = apply_loop_event(
            session,
            &mut events,
            &mut state,
            (&mut ctx, &mut preview),
            next,
        )
        .await;
        pending_event = next_pending;
        force_full_repaint |= next_full;
        needs_redraw |= next_draw;
    }

    preview
        .hd
        .clear_if_deactivated(&mut stdout(), state.graphics_protocol, false);
    draft_tasks::flush_and_drain_drafts(&mut ctx, &mut state, rx).await;
    ctx.shutdown_realtime().await;
    info!("kerm-chat TUI exited cleanly");
    Ok(())
}

#[expect(
    clippy::future_not_send,
    reason = "termina 0.3 EventStream filter lacks + Send + Sync; TUI loop runs on main thread"
)]
async fn apply_loop_event(
    session: &mut TerminalSession,
    events: &mut Option<EventStream>,
    state: &mut AppState,
    rt: (&mut RuntimeContext, &mut PreviewLoop),
    event: LoopEvent,
) -> (Option<LoopEvent>, bool, bool) {
    let (ctx, preview) = rt;
    match event {
        LoopEvent::Action(action) => {
            let (pending, redraw, meet_launch) = handle_action(session, state, ctx, action);
            if let Some(req) = meet_launch {
                let done = meet_launch::launch_from_loop(
                    session,
                    events,
                    &mut preview.hd,
                    (state.graphics_protocol, state.workspace_generation),
                    req,
                )
                .await;
                if let Some(rt) = &ctx.realtime {
                    rt.wake();
                }
                (Some(LoopEvent::Action(done)), true, true)
            } else {
                (pending, redraw, true)
            }
        }
        LoopEvent::Redraw => (None, true, true),
        LoopEvent::HdFrameReady => (None, false, true),
        LoopEvent::Ignore => (None, false, false),
    }
}

fn draw_frame(
    session: &mut TerminalSession,
    state: &mut AppState,
    full_repaint: bool,
    hd_cache: &mut HdPreviewCache,
) -> Result<()> {
    draw_frame_once(session, state, full_repaint, hd_cache)?;
    if state.reconcile_narrow_thread_focus() {
        draw_frame_once(session, state, false, hd_cache)?;
    }
    Ok(())
}

fn draw_frame_once(
    session: &mut TerminalSession,
    state: &AppState,
    full_repaint: bool,
    hd_cache: &mut HdPreviewCache,
) -> Result<()> {
    session.sync_background(state.theme.surface_base);
    session.draw_synchronized(
        full_repaint,
        |frame| {
            ui::draw(frame, state);
            let buf = frame.buffer_mut();
            let fixes = collect_frame_fixes(buf, state);
            let osc8_bytes = encode_osc8_overlays(buf, state);
            fixes.strip_tails(buf);
            (fixes, osc8_bytes)
        },
        |(fixes, osc8_bytes), terminal, out| {
            fixes.flush(terminal.backend_mut(), out);
            flush_osc8_overlays(&osc8_bytes, out);
            flush_hd_preview(state, hd_cache, out);
        },
    )?;
    Ok(())
}

/// Reduces an action — coalescing queued same-direction wheel events from the terminal input
/// buffer — and dispatches its effects. Returns any non-matching terminal event peeked while
/// draining so it runs next in exact order.
fn handle_action(
    session: &mut TerminalSession,
    state: &mut AppState,
    ctx: &mut RuntimeContext,
    action: Action,
) -> (Option<LoopEvent>, bool, Option<MeetLaunchRequest>) {
    let direction = match &action {
        Action::Mouse(mouse) => wheel_scroll_direction(mouse.kind),
        _ => None,
    };
    let mut effects = reduce(state, action);
    let pending = coalesce_wheel_burst(state, &mut effects, direction, || {
        session.poll_ready_event()
    });
    let redraw = effects
        .iter()
        .any(|e| matches!(e, Effect::Session(crate::action::SessionEffect::Redraw)));
    let (remaining, meet_launch) = meet_launch::extract_meet_launch(effects);
    dispatch_effects(Some(session), ctx, state, remaining);
    (pending, redraw, meet_launch)
}

/// Applies up to `kerm_tui::MAX_WHEEL_STEPS_PER_FRAME` queued same-direction wheel events after
/// the triggering one, returning the first non-matching meaningful event to run next in order.
fn coalesce_wheel_burst(
    state: &mut AppState,
    effects: &mut Vec<Effect>,
    direction: Option<MouseEventKind>,
    next_ready: impl FnMut() -> Option<TerminalEvent>,
) -> Option<LoopEvent> {
    let direction = direction?;
    let leftover = drain_wheel_burst(direction, next_ready, |mouse| {
        effects.extend(reduce(state, Action::Mouse(mouse)));
    });
    leftover.map(|ev| terminal_event_to_loop(ev, state))
}

#[derive(Default)]
struct PreviewLoop {
    hd: HdPreviewCache,
    frame_timer: PreviewFrameTimer,
}

#[expect(
    clippy::future_not_send,
    reason = "termina 0.3 EventStream filter lacks + Send + Sync; TUI loop runs on main thread"
)]
async fn next_ui_event(
    rx: &mut mpsc::Receiver<Action>,
    events: &mut EventStream,
    tick: &mut tokio::time::Interval,
    state: &mut AppState,
    preview: &mut PreviewLoop,
) -> LoopEvent {
    tokio::select! {
        maybe_action = rx.recv() => maybe_action.map_or(LoopEvent::Ignore, LoopEvent::Action),
        Some(encoded) = preview.hd.recv_encoded() => {
            if preview.hd.apply_encoded(encoded) { LoopEvent::HdFrameReady } else { LoopEvent::Ignore }
        }
        _ = tick.tick(), if state.needs_tick() => LoopEvent::Action(Action::Tick),
        () = preview.frame_timer.wait() => {
            LoopEvent::Action(Action::Media(MediaAction::AdvancePreviewFrame))
        }
        maybe_event = events.next() => {
            terminal_event_to_loop(kerm_tui::map_terminal_event(maybe_event), state)
        }
    }
}

#[cfg(test)]
fn map_terminal_event(
    maybe_event: Option<std::io::Result<kerm_tui::event::Event>>,
    state: &mut AppState,
) -> LoopEvent {
    terminal_event_to_loop(kerm_tui::map_terminal_event(maybe_event), state)
}

fn terminal_event_to_loop(event: TerminalEvent, state: &mut AppState) -> LoopEvent {
    match event {
        TerminalEvent::Key(key) => LoopEvent::Action(Action::Key(key)),
        TerminalEvent::Mouse(mouse) => LoopEvent::Action(Action::Mouse(mouse)),
        TerminalEvent::Paste(text) => LoopEvent::Action(Action::Paste(text)),
        TerminalEvent::FocusGained => LoopEvent::Action(Action::FocusChanged(true)),
        TerminalEvent::FocusLost => LoopEvent::Action(Action::FocusChanged(false)),
        TerminalEvent::ColorSchemeChanged(mode) => {
            tracing::debug!(?mode, "terminal reported color scheme change");
            LoopEvent::Action(Action::ColorSchemeChanged(mode))
        }
        TerminalEvent::Redraw => LoopEvent::Redraw,
        TerminalEvent::Quit => {
            state.should_quit = true;
            LoopEvent::Ignore
        }
        TerminalEvent::Ignore => LoopEvent::Ignore,
    }
}

pub(super) async fn send_action(tx: &mpsc::Sender<Action>, action: Action) {
    if tx.send(action).await.is_err() {
        tracing::debug!("UI action channel closed; dropping background result");
    }
}
