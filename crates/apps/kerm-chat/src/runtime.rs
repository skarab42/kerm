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

use std::io::stdout;

use color_eyre::Result;
use crossterm::event::{Event, EventStream, MouseEventKind};
use futures_util::StreamExt;
use kerm_chat_api::{BearerToken, ChatClient};
use kerm_tui::{
    TerminalEvent, TerminalSession, ThemePreset, UI_TICK_INTERVAL, clear_hd_on_deactivate,
    drain_wheel_burst, poll_ready_terminal_event, wheel_scroll_direction,
};
use rust_i18n::t;
use tokio::{sync::mpsc, time::interval};
use tracing::{info, warn};
use uuid::Uuid;

#[cfg(test)]
use self::{context::RefreshCoalescer, render_fix::collect_chat_line_tails};
use self::{
    context::{RealtimeHandle, RuntimeContext},
    effects::dispatch_effects,
    hd_preview::{HdPreviewCache, flush_hd_preview, is_hd_preview_active},
    render_fix::{collect_frame_fixes, flush_line_tails, flush_split_reanchors},
    session_effects::spawn_workspace_load,
};
use crate::{
    action::{Action, Effect, WorkspaceAction, reduce},
    config::{ConfigStore, UserConfig},
    loader::LoadError,
    state::{AppState, MouseCapture, MutedVisibility},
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
    let mut session = TerminalSession::enter_with_mouse(user_config.ui.mouse_capture);
    let (state, ctx, rx) = init_runtime_session(store, user_config, initial_token.as_deref());
    run_loop(&mut session, state, ctx, rx).await
}

async fn run_loop(
    session: &mut TerminalSession,
    mut state: AppState,
    mut ctx: RuntimeContext,
    mut rx: mpsc::Receiver<Action>,
) -> Result<()> {
    let mut events = EventStream::new();
    let mut tick = interval(UI_TICK_INTERVAL);
    let mut needs_redraw = true;
    let mut force_full_repaint = false;
    let mut hd_cache = HdPreviewCache::default();
    let mut pending_event: Option<LoopEvent> = None;

    while !state.should_quit {
        let hd_now = is_hd_preview_active(&state);
        let proto = state.graphics_protocol;
        if clear_hd_on_deactivate(&mut stdout(), proto, &mut hd_cache.was_active, hd_now) {
            hd_cache.clear();
            force_full_repaint = true;
            needs_redraw = true;
        }
        if needs_redraw {
            draw_frame(session, &state, force_full_repaint, &mut hd_cache)?;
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
                pending_event = handle_action(session, &mut state, &mut ctx, action);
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

    let proto = state.graphics_protocol;
    clear_hd_on_deactivate(&mut stdout(), proto, &mut hd_cache.was_active, false);
    effects::flush_and_drain_drafts(&mut ctx, &mut state).await;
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
        user_config.ui.theme,
        &env_display,
        initial_token,
        user_config.workspace.clone(),
        &tx,
    );
    state.mouse_capture = MouseCapture::from_bool(user_config.ui.mouse_capture);
    if user_config.hide_muted {
        state.muted_visibility = MutedVisibility::Hidden;
    }
    state.seed_command_history(store.load_command_history());
    state.seed_collapsed_sections(user_config.collapsed_sections.clone());
    let ctx = RuntimeContext::new(api, store, user_config, tx);
    (state, ctx, rx)
}

fn draw_frame(
    session: &mut TerminalSession,
    state: &AppState,
    full_repaint: bool,
    hd_cache: &mut HdPreviewCache,
) -> Result<()> {
    session.draw_synchronized(
        full_repaint,
        |frame| {
            let mut tails = Vec::new();
            let mut reanchors = Vec::new();
            ui::draw(frame, state);
            collect_frame_fixes(frame.buffer_mut(), state, &mut tails, &mut reanchors);
            (tails, reanchors)
        },
        |(tails, reanchors), terminal, out| {
            flush_split_reanchors(&reanchors, terminal.backend_mut(), out);
            flush_line_tails(&tails, out);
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
) -> Option<LoopEvent> {
    let direction = match &action {
        Action::Mouse(mouse) => wheel_scroll_direction(mouse.kind),
        _ => None,
    };
    let mut effects = reduce(state, action);
    let pending = coalesce_wheel_burst(state, &mut effects, direction, poll_ready_terminal_event);
    dispatch_effects(Some(session), ctx, state, effects);
    pending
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

pub(super) async fn send_action(tx: &mpsc::Sender<Action>, action: Action) {
    if tx.send(action).await.is_err() {
        tracing::debug!("UI action channel closed; dropping background result");
    }
}

fn auth_failed_action(
    generation: u64,
    reason: String,
    env_path_display: impl Into<String>,
) -> Action {
    Action::Workspace(WorkspaceAction::AuthFailed {
        generation,
        reason,
        env_path_display: env_path_display.into(),
    })
}

fn unauthorized_action(err: &LoadError, env_path_display: &str, generation: u64) -> Option<Action> {
    err.is_unauthorized
        .then(|| auth_failed_action(generation, err.message.clone(), env_path_display))
}

fn load_error_to_action_with(
    err: LoadError,
    env_path_display: &str,
    generation: u64,
    on_other: impl FnOnce(String) -> Action,
) -> Action {
    if err.is_unauthorized {
        auth_failed_action(generation, err.message, env_path_display)
    } else {
        on_other(err.message)
    }
}

fn load_error_to_action(
    err: LoadError,
    env_path_display: &str,
    generation: u64,
    channel_id: Option<Uuid>,
    request_id: Option<u64>,
) -> Action {
    load_error_to_action_with(err, env_path_display, generation, |message| {
        Action::Workspace(WorkspaceAction::ApiError {
            generation,
            channel_id,
            request_id,
            message,
        })
    })
}
