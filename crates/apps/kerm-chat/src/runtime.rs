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
    event::{Event, EventStream, KeyEventKind, MouseButton, MouseEventKind},
    execute,
    terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate},
};
use futures_util::StreamExt;
use kerm_chat_api::{BearerToken, ChatClient};
use kerm_tui::{TerminalSession, ThemePreset, normalize_altgr_key};
use rust_i18n::t;
use tokio::{sync::mpsc, time::interval};
use tracing::info;
use uuid::Uuid;

#[cfg(test)]
use self::{context::PostsRefreshCoalescer, render_fix::collect_chat_line_tails};
use self::{
    context::{InFlightGuard, RealtimeHandle, RuntimeContext},
    effects::dispatch_effects,
    hd_preview::{HdPreviewCache, clear_closed_hd_preview, flush_hd_preview, is_hd_preview_active},
    render_fix::{collect_frame_fixes, flush_line_tails, flush_split_reanchors},
};
use crate::{
    action::{Action, reduce},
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
    let env_display = store.env_path().display().to_string();
    let (tx, mut rx) = mpsc::channel::<Action>(ACTION_CHANNEL_CAPACITY);

    let (mut state, api) = build_initial_state(
        user_config.theme,
        &env_display,
        initial_token.as_deref(),
        user_config.workspace.clone(),
        &tx,
    );
    state.seed_command_history(store.load_command_history());
    state.seed_collapsed_sections(user_config.collapsed_sections.clone());

    let mut ctx = RuntimeContext::new(api, store, user_config, tx);
    let mut events = EventStream::new();
    let mut tick = interval(Duration::from_millis(150));
    let mut needs_redraw = true;
    let mut force_full_repaint = false;
    let mut hd_cache = HdPreviewCache::default();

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
        match next_ui_event(&mut rx, &mut events, &mut tick, &mut state, &mut hd_cache).await {
            LoopEvent::Action(action) => {
                let effects = reduce(&mut state, action);
                dispatch_effects(&mut ctx, &state, effects);
                needs_redraw = true;
            }
            LoopEvent::Redraw => {
                force_full_repaint = true;
                needs_redraw = true;
            }
            LoopEvent::HdFrameReady => {
                needs_redraw = true;
            }
            LoopEvent::Ignore => {}
        }
    }

    info!("kerm-chat TUI exited cleanly");
    Ok(())
}

fn draw_frame(
    terminal: &mut ratatui::DefaultTerminal,
    state: &AppState,
    full_repaint: bool,
    hd_cache: &mut HdPreviewCache,
) -> Result<()> {
    let mut out = stdout();
    let _ = execute!(out, BeginSynchronizedUpdate);
    if full_repaint {
        let _ = terminal.clear();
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
    let _ = execute!(out, EndSynchronizedUpdate);
    result?;
    Ok(())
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
    match maybe_event {
        Some(Ok(Event::Key(key)))
            if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat)
                && (key.code == crossterm::event::KeyCode::F(5)
                    || (key.code == crossterm::event::KeyCode::Char('l')
                        && key
                            .modifiers
                            .contains(crossterm::event::KeyModifiers::CONTROL))) =>
        {
            LoopEvent::Redraw
        }
        Some(Ok(Event::Key(key)))
            if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) =>
        {
            LoopEvent::Action(Action::Key(normalize_altgr_key(key)))
        }
        Some(Ok(Event::Mouse(mouse)))
            if matches!(
                mouse.kind,
                MouseEventKind::Down(MouseButton::Left)
                    | MouseEventKind::ScrollUp
                    | MouseEventKind::ScrollDown
            ) =>
        {
            LoopEvent::Action(Action::Mouse(mouse))
        }
        Some(Ok(Event::Paste(text))) => LoopEvent::Action(Action::Paste(text)),
        Some(Ok(Event::Resize(_, _))) => LoopEvent::Redraw,
        Some(Err(_)) | None => {
            state.should_quit = true;
            LoopEvent::Ignore
        }
        _ => LoopEvent::Ignore,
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
            |_| {
                (
                    AppState::onboarding(
                        preset,
                        env_display.to_owned(),
                        Some(t!("error.invalid_token").into_owned()),
                    ),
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
        let _ = tx.send(action).await;
    });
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
