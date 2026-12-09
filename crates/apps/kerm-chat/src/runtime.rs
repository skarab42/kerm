//! Async TEA runtime loop connecting terminal events, `kchat-api`, `kchat-realtime`, and Ratatui.

mod api_tasks;
mod context;
mod effects;
mod hd_preview;
mod media_tasks;
mod mutation_tasks;
mod render_fix;
mod session_effects;
#[cfg(test)]
mod tests;
mod thread_tasks;
mod transfer_tasks;

use std::{io::stdout, time::Duration};

use color_eyre::Result;
use crossterm::{
    event::{Event, EventStream},
    execute,
    terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate},
};
use futures_util::StreamExt;
use kerm_chat_api::{BearerToken, ChatClient};
use kerm_tui::{TerminalEvent, TerminalSession, ThemePreset};
use rust_i18n::t;
use tokio::{sync::mpsc, time::interval};
use tracing::{info, warn};
use uuid::Uuid;

#[cfg(test)]
use self::{context::RefreshCoalescer, render_fix::collect_chat_line_tails};
use self::{
    context::{RealtimeHandle, RuntimeContext},
    effects::dispatch_effects,
    hd_preview::{HdPreviewCache, clear_closed_hd_preview, flush_hd_preview, is_hd_preview_active},
    render_fix::{collect_frame_fixes, flush_line_tails, flush_split_reanchors},
};
use crate::{
    action::{Action, Effect, reduce},
    config::{ConfigStore, UserConfig},
    loader::{LoadError, load_workspace},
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
pub(crate) async fn run(
    store: ConfigStore,
    user_config: UserConfig,
    initial_token: Option<String>,
) -> Result<()> {
    let mut session = TerminalSession::enter();
    run_loop(session.terminal_mut(), store, user_config, initial_token).await
}

async fn run_loop(
    terminal: &mut ratatui::DefaultTerminal,
    store: ConfigStore,
    user_config: UserConfig,
    initial_token: Option<String>,
) -> Result<()> {
    let (mut state, mut ctx, mut rx) =
        init_runtime_session(store, user_config, initial_token.as_deref());
    let mut events = EventStream::new();
    let mut tick = interval(Duration::from_millis(150));
    let mut needs_redraw = true;
    let mut force_full_repaint = false;
    let mut hd_cache = HdPreviewCache::default();
    let mut pending_event: Option<LoopEvent> = None;

    while !state.should_quit {
        let hd_now = is_hd_preview_active(&state);
        if clear_closed_hd_preview(&state, &mut hd_cache, hd_now) {
            force_full_repaint = true;
            needs_redraw = true;
        }
        if needs_redraw {
            draw_frame(terminal, &state, force_full_repaint, &mut hd_cache)?;
            hd_cache.was_active = hd_now;
            force_full_repaint = false;
            needs_redraw = false;
        }
        let next = match pending_event.take() {
            Some(ev) => ev,
            None => next_ui_event(&mut rx, &mut events, &mut tick, &mut state, &mut hd_cache).await,
        };
        match next {
            LoopEvent::Action(action) => {
                pending_event = handle_action(&mut state, &mut ctx, action);
                needs_redraw = true;
            }
            LoopEvent::Redraw => {
                force_full_repaint = true;
                needs_redraw = true;
            }
            LoopEvent::HdFrameReady => needs_redraw = true,
            LoopEvent::Ignore => {}
        }
    }

    info!("kerm-chat TUI exited cleanly");
    Ok(())
}

fn init_runtime_session(
    store: ConfigStore,
    user_config: UserConfig,
    initial_token: Option<&str>,
) -> (AppState, RuntimeContext, mpsc::Receiver<Action>) {
    let env_display = store.env_path().display().to_string();
    let (tx, rx) = mpsc::channel::<Action>(ACTION_CHANNEL_CAPACITY);
    let (mut state, api) = build_initial_state(
        user_config.theme,
        &env_display,
        initial_token,
        user_config.workspace.clone(),
        &tx,
    );
    state.seed_command_history(store.load_command_history());
    state.seed_collapsed_sections(user_config.collapsed_sections.clone());
    let ctx = RuntimeContext::new(api, store, user_config, tx);
    (state, ctx, rx)
}

fn draw_frame(
    terminal: &mut ratatui::DefaultTerminal,
    state: &AppState,
    full_repaint: bool,
    hd_cache: &mut HdPreviewCache,
) -> Result<()> {
    let mut out = stdout();
    if let Err(err) = execute!(out, BeginSynchronizedUpdate) {
        warn!(error = %err, "failed to begin synchronized terminal update");
    }
    if full_repaint && let Err(err) = terminal.clear() {
        warn!(error = %err, "failed to clear terminal before full repaint");
    }
    let mut tails = Vec::new();
    let mut reanchors = Vec::new();
    let result = terminal
        .draw(|frame| {
            ui::draw(frame, state);
            collect_frame_fixes(frame.buffer_mut(), state, &mut tails, &mut reanchors);
        })
        .map(|_| ());
    if result.is_ok() {
        flush_split_reanchors(&reanchors, terminal.backend_mut(), &mut out);
        flush_line_tails(&tails, &mut out);
        flush_hd_preview(state, hd_cache, &mut out);
    }
    if let Err(err) = execute!(out, EndSynchronizedUpdate) {
        warn!(error = %err, "failed to end synchronized terminal update");
    }
    result?;
    Ok(())
}

/// Extra queued same-direction wheel events applied per frame beyond the triggering one.
/// The rest stay queued in `crossterm`'s input buffer for subsequent frames, so trackpad
/// momentum bursts drain at a bounded pace without one unbounded jump or 1-frame-per-tick lag.
const MAX_WHEEL_STEPS_PER_FRAME: usize = 6;

/// Upper bound on raw ignored terminal events (e.g. `MouseEventKind::Moved`, `KeyEventKind::Release`)
/// skipped while draining a queued wheel burst so cursor motion cannot spin the drain loop.
const MAX_COALESCE_POLLS: usize = 32;

/// Wheel direction of an action, when the action is a vertical wheel scroll.
const fn wheel_direction(action: &Action) -> Option<crossterm::event::MouseEventKind> {
    match action {
        Action::Mouse(mouse) => match mouse.kind {
            kind @ (crossterm::event::MouseEventKind::ScrollUp
            | crossterm::event::MouseEventKind::ScrollDown) => Some(kind),
            _ => None,
        },
        _ => None,
    }
}

/// Reduces an action — coalescing queued same-direction wheel events from the terminal input
/// buffer — and dispatches its effects. Returns any non-matching terminal event peeked while
/// draining so it runs next in exact order.
fn handle_action(
    state: &mut AppState,
    ctx: &mut RuntimeContext,
    action: Action,
) -> Option<LoopEvent> {
    let direction = wheel_direction(&action);
    let mut effects = reduce(state, action);
    let pending = coalesce_wheel_burst(state, &mut effects, direction, poll_ready_terminal_event);
    dispatch_effects(ctx, state, effects);
    pending
}

/// Non-blocking poll of `crossterm`'s shared internal event reader without touching
/// `EventStream`'s background waker.
fn poll_ready_terminal_event() -> Option<TerminalEvent> {
    match crossterm::event::poll(Duration::ZERO) {
        Ok(true) => Some(kerm_tui::map_terminal_event(Some(crossterm::event::read()))),
        Ok(false) => None,
        Err(err) => {
            warn!(error = %err, "failed to poll ready terminal events during wheel coalesce");
            None
        }
    }
}

/// Applies up to [`MAX_WHEEL_STEPS_PER_FRAME`] queued same-direction wheel events after the
/// triggering one. Ignored events (such as `MouseEventKind::Moved`) are skipped; the first
/// non-matching meaningful event is returned to run on the next loop iteration in order.
fn coalesce_wheel_burst(
    state: &mut AppState,
    effects: &mut Vec<Effect>,
    direction: Option<crossterm::event::MouseEventKind>,
    mut next_ready: impl FnMut() -> Option<TerminalEvent>,
) -> Option<LoopEvent> {
    let direction = direction?;
    let mut applied = 0;
    for _ in 0..MAX_COALESCE_POLLS {
        if applied >= MAX_WHEEL_STEPS_PER_FRAME {
            break;
        }
        let Some(event) = next_ready() else {
            break;
        };
        match event {
            TerminalEvent::Mouse(mouse) if mouse.kind == direction => {
                effects.extend(reduce(state, Action::Mouse(mouse)));
                applied += 1;
            }
            TerminalEvent::Ignore => {}
            other => return Some(terminal_event_to_loop(other, state)),
        }
    }
    None
}

async fn next_ui_event(
    rx: &mut mpsc::Receiver<Action>,
    events: &mut EventStream,
    tick: &mut tokio::time::Interval,
    state: &mut AppState,
    hd_cache: &mut HdPreviewCache,
) -> LoopEvent {
    tokio::select! {
        maybe_action = rx.recv() => maybe_action.map_or(LoopEvent::Ignore, LoopEvent::Action),
        Some(encoded) = hd_cache.recv_encoded() => {
            if hd_cache.apply_encoded(encoded) {
                LoopEvent::HdFrameReady
            } else {
                LoopEvent::Ignore
            }
        }
        _ = tick.tick(), if state.needs_tick() => LoopEvent::Action(Action::Tick),
        maybe_event = events.next() => map_terminal_event(maybe_event, state),
    }
}

fn map_terminal_event(
    maybe_event: Option<std::io::Result<Event>>,
    state: &mut AppState,
) -> LoopEvent {
    terminal_event_to_loop(kerm_tui::map_terminal_event(maybe_event), state)
}

fn terminal_event_to_loop(event: TerminalEvent, state: &mut AppState) -> LoopEvent {
    match event {
        TerminalEvent::Key(key) => LoopEvent::Action(Action::Key(key)),
        TerminalEvent::Mouse(mouse) => LoopEvent::Action(Action::Mouse(mouse)),
        TerminalEvent::Paste(text) => LoopEvent::Action(Action::Paste(text)),
        TerminalEvent::Redraw => LoopEvent::Redraw,
        TerminalEvent::Quit => {
            state.should_quit = true;
            LoopEvent::Ignore
        }
        TerminalEvent::Ignore => LoopEvent::Ignore,
    }
}

fn build_initial_state(
    preset: ThemePreset,
    env_display: &str,
    initial_token: Option<&str>,
    preferred_workspace: Option<String>,
    tx: &mpsc::Sender<Action>,
) -> (AppState, Option<ChatClient>) {
    let Some(raw) = initial_token else {
        return (
            AppState::onboarding(preset, env_display.to_owned(), None),
            None,
        );
    };

    BearerToken::parse(raw)
        .map_err(kerm_chat_api::ApiError::from)
        .and_then(|token| ChatClient::new(&token))
        .map_or_else(
            |err| {
                warn!(error = ?err, "failed to initialize kChat client from stored token");
                let msg = match err {
                    kerm_chat_api::ApiError::InvalidInput { .. } => {
                        t!("error.invalid_token").into_owned()
                    }
                    other => other.to_string(),
                };
                (
                    AppState::onboarding(preset, env_display.to_owned(), Some(msg)),
                    None,
                )
            },
            |api| {
                let state = AppState::new(preset);
                spawn_workspace_load(
                    api.clone(),
                    preferred_workspace,
                    env_display.to_owned(),
                    state.workspace_generation,
                    tx.clone(),
                );
                (state, Some(api))
            },
        )
}

fn spawn_workspace_load(
    api: ChatClient,
    preferred_workspace: Option<String>,
    env_path_display: String,
    generation: u64,
    tx: mpsc::Sender<Action>,
) {
    tokio::spawn(async move {
        let action = match load_workspace(&api, preferred_workspace.as_deref()).await {
            Ok(snapshot) => Action::WorkspaceLoaded {
                generation,
                snapshot: Box::new(snapshot),
            },
            Err(err) => load_error_to_action(err, env_path_display, generation, None, None),
        };
        send_action(&tx, action).await;
    });
}

pub(super) async fn send_action(tx: &mpsc::Sender<Action>, action: Action) {
    if tx.send(action).await.is_err() {
        tracing::debug!("UI action channel closed; dropping background result");
    }
}

fn load_error_to_action(
    err: LoadError,
    env_path_display: String,
    generation: u64,
    channel_id: Option<Uuid>,
    request_id: Option<u64>,
) -> Action {
    if err.is_unauthorized {
        Action::AuthFailed {
            generation,
            reason: err.message,
            env_path_display,
        }
    } else {
        Action::ApiError {
            generation,
            channel_id,
            request_id,
            message: err.message,
        }
    }
}
