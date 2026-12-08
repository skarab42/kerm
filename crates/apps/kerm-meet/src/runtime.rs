//! Async TEA runtime loop connecting terminal events, `kerm-meet-rt`, and Ratatui.

#[cfg(test)]
mod tests;

use std::{io::stdout, time::Duration};

use color_eyre::Result;
use crossterm::{
    event::{Event, EventStream},
    execute,
    terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate},
};
use futures_util::StreamExt;
use kerm_meet_rt::{DisplayName, MeetCommand, MeetEvent, MeetSessionConfig, RoomName, run_session};
use kerm_tui::{TerminalEvent, TerminalSession, collect_rect_line_tails, flush_line_tails};
use tokio::{sync::mpsc, task::JoinHandle, time::interval};
use tracing::{info, warn};

use crate::{
    action::{Action, Effect, reduce},
    config::{ConfigStore, MeetConfig},
    state::{AppState, Overlay, Screen},
    ui,
};

const ACTION_CHANNEL_CAPACITY: usize = 64;
const GRACEFUL_DISCONNECT_TIMEOUT: Duration = Duration::from_millis(500);

struct SessionHandle {
    session: JoinHandle<()>,
    forwarder: JoinHandle<()>,
    cmd_tx: mpsc::Sender<MeetCommand>,
}

async fn disconnect_gracefully(handle: SessionHandle) {
    let SessionHandle {
        mut session,
        forwarder,
        cmd_tx,
    } = handle;
    let _ = cmd_tx.try_send(MeetCommand::Disconnect);
    drop(cmd_tx);
    if tokio::time::timeout(GRACEFUL_DISCONNECT_TIMEOUT, &mut session)
        .await
        .is_err()
    {
        session.abort();
    }
    forwarder.abort();
}

struct RuntimeContext {
    store: ConfigStore,
    config: MeetConfig,
    tx: mpsc::Sender<Action>,
    active_session: Option<SessionHandle>,
}

enum LoopEvent {
    Action(Action),
    Redraw,
    Ignore,
}

/// Runs the interactive `kerm-meet` TUI event loop.
pub(crate) async fn run(
    store: ConfigStore,
    config: MeetConfig,
    initial_room: Option<String>,
) -> Result<()> {
    let mut session = TerminalSession::enter();
    run_loop(session.terminal_mut(), store, config, initial_room).await
}

async fn run_loop(
    terminal: &mut ratatui::DefaultTerminal,
    store: ConfigStore,
    config: MeetConfig,
    initial_room: Option<String>,
) -> Result<()> {
    let (tx, mut rx) = mpsc::channel::<Action>(ACTION_CHANNEL_CAPACITY);
    let mut state = AppState::new(
        config.theme,
        config.nick.clone(),
        config.recent_rooms.clone(),
    );
    let mut ctx = RuntimeContext {
        store,
        config,
        tx: tx.clone(),
        active_session: None,
    };

    if let Some(room) = initial_room {
        let effects = reduce(&mut state, Action::JoinRequested(room));
        dispatch_effects(&mut ctx, effects).await;
    }

    let mut events = EventStream::new();
    let mut tick = interval(Duration::from_millis(150));
    let mut needs_redraw = true;
    let mut force_full_repaint = false;

    while !state.should_quit {
        if needs_redraw {
            draw_frame(terminal, &mut state, force_full_repaint)?;
            force_full_repaint = false;
            needs_redraw = false;
        }
        let event = next_ui_event(&mut rx, &mut events, &mut tick, &mut state).await;
        apply_loop_event(
            event,
            &mut state,
            &mut ctx,
            &mut needs_redraw,
            &mut force_full_repaint,
        )
        .await;
    }

    if let Some(handle) = ctx.active_session.take() {
        disconnect_gracefully(handle).await;
    }
    info!("kerm-meet TUI exited cleanly");
    Ok(())
}

async fn apply_loop_event(
    event: LoopEvent,
    state: &mut AppState,
    ctx: &mut RuntimeContext,
    needs_redraw: &mut bool,
    force_full_repaint: &mut bool,
) {
    match event {
        LoopEvent::Action(action) => {
            let effects = reduce(state, action);
            dispatch_effects(ctx, effects).await;
            *needs_redraw = true;
        }
        LoopEvent::Redraw => {
            *force_full_repaint = true;
            *needs_redraw = true;
        }
        LoopEvent::Ignore => {}
    }
}

async fn dispatch_effects(ctx: &mut RuntimeContext, effects: Vec<Effect>) {
    for effect in effects {
        match effect {
            Effect::Connect {
                generation,
                room,
                nick,
            } => start_meet_session(ctx, generation, room, nick).await,
            Effect::SendMeetCommand(cmd) => {
                if let Some(handle) = &ctx.active_session {
                    let _ = handle.cmd_tx.try_send(cmd);
                }
            }
            Effect::DisconnectSession => {
                if let Some(handle) = ctx.active_session.take() {
                    disconnect_gracefully(handle).await;
                }
            }
            Effect::SaveTheme(preset) => {
                ctx.config.theme = preset;
                if let Err(err) = ctx.store.save_config(&ctx.config) {
                    warn!(error = %err, "failed to persist theme preset");
                }
            }
        }
    }
}

async fn start_meet_session(
    ctx: &mut RuntimeContext,
    generation: u64,
    room: RoomName,
    nick: DisplayName,
) {
    if let Some(prev) = ctx.active_session.take() {
        disconnect_gracefully(prev).await;
    }
    nick.as_str().clone_into(&mut ctx.config.nick);
    if let Err(err) = ctx.store.record_recent_room(&mut ctx.config, room.as_str()) {
        warn!(error = %err, "failed to persist recent room");
    }

    let session_cfg = MeetSessionConfig::production(room, nick);
    ctx.active_session = Some(spawn_session_handle(
        session_cfg,
        generation,
        ctx.tx.clone(),
    ));
}

fn spawn_session_handle(
    session_cfg: MeetSessionConfig,
    generation: u64,
    ui_tx: mpsc::Sender<Action>,
) -> SessionHandle {
    let (ev_tx, mut ev_rx) = mpsc::channel::<MeetEvent>(64);
    let (cmd_tx, cmd_rx) = mpsc::channel::<MeetCommand>(32);
    let session = tokio::spawn(run_session(session_cfg, ev_tx, cmd_rx));

    let forwarder = tokio::spawn(async move {
        while let Some(event) = ev_rx.recv().await {
            if ui_tx
                .send(Action::Meet { generation, event })
                .await
                .is_err()
            {
                break;
            }
        }
    });

    SessionHandle {
        session,
        forwarder,
        cmd_tx,
    }
}

fn draw_frame(
    terminal: &mut ratatui::DefaultTerminal,
    state: &mut AppState,
    full_repaint: bool,
) -> Result<()> {
    let mut out = stdout();
    let _ = execute!(out, BeginSynchronizedUpdate);
    if full_repaint {
        let _ = terminal.clear();
    }
    let mut tails = Vec::new();
    let result = terminal
        .draw(|frame| {
            ui::draw(frame, state);
            if state.screen == Screen::Room && state.overlay == Overlay::None {
                collect_rect_line_tails(
                    frame.buffer_mut(),
                    state.layout.get().chat_area,
                    &mut tails,
                );
            }
        })
        .map(|_| ());
    if result.is_ok() {
        flush_line_tails(&tails, &mut out);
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
) -> LoopEvent {
    tokio::select! {
        maybe_action = rx.recv() => maybe_action.map_or(LoopEvent::Ignore, LoopEvent::Action),
        _ = tick.tick(), if state.needs_tick() => LoopEvent::Action(Action::Tick),
        maybe_event = events.next() => map_terminal_event(maybe_event, state),
    }
}

fn map_terminal_event(
    maybe_event: Option<std::io::Result<Event>>,
    state: &mut AppState,
) -> LoopEvent {
    match kerm_tui::map_terminal_event(maybe_event) {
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
