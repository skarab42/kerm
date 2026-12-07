//! Async TEA runtime loop connecting terminal events, `kerm-meet-rt`, and Ratatui.

use std::{io::stdout, time::Duration};

use color_eyre::Result;
use crossterm::{
    event::{Event, EventStream, KeyCode, KeyEventKind, KeyModifiers},
    execute,
    terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate},
};
use futures_util::StreamExt;
use kerm_meet_rt::{DisplayName, MeetCommand, MeetEvent, MeetSessionConfig, RoomName, run_session};
use kerm_tui::{TerminalSession, normalize_altgr_key};
use tokio::{sync::mpsc, task::JoinHandle, time::interval};
use tracing::{info, warn};

use crate::{
    action::{Action, Effect, reduce},
    config::{ConfigStore, MeetConfig},
    state::AppState,
    ui,
};

const ACTION_CHANNEL_CAPACITY: usize = 64;

struct SessionHandle {
    session: JoinHandle<()>,
    forwarder: JoinHandle<()>,
    cmd_tx: mpsc::Sender<MeetCommand>,
}

impl SessionHandle {
    fn abort(self) {
        self.session.abort();
        self.forwarder.abort();
    }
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
        dispatch_effects(&mut ctx, effects);
    }

    let mut events = EventStream::new();
    let mut tick = interval(Duration::from_millis(150));
    let mut needs_redraw = true;
    let mut force_full_repaint = false;

    while !state.should_quit {
        if needs_redraw {
            draw_frame(terminal, &state, force_full_repaint)?;
            force_full_repaint = false;
            needs_redraw = false;
        }
        match next_ui_event(&mut rx, &mut events, &mut tick, &mut state).await {
            LoopEvent::Action(action) => {
                let effects = reduce(&mut state, action);
                dispatch_effects(&mut ctx, effects);
                needs_redraw = true;
            }
            LoopEvent::Redraw => {
                force_full_repaint = true;
                needs_redraw = true;
            }
            LoopEvent::Ignore => {}
        }
    }

    if let Some(handle) = ctx.active_session.take() {
        let _ = handle.cmd_tx.try_send(MeetCommand::Disconnect);
        handle.abort();
    }
    info!("kerm-meet TUI exited cleanly");
    Ok(())
}

fn dispatch_effects(ctx: &mut RuntimeContext, effects: Vec<Effect>) {
    for effect in effects {
        match effect {
            Effect::Connect { room, nick } => start_meet_session(ctx, room, nick),
            Effect::SendMeetCommand(cmd) => {
                if let Some(handle) = &ctx.active_session {
                    let _ = handle.cmd_tx.try_send(cmd);
                }
            }
            Effect::DisconnectSession => {
                if let Some(handle) = ctx.active_session.take() {
                    let _ = handle.cmd_tx.try_send(MeetCommand::Disconnect);
                    handle.abort();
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

fn start_meet_session(ctx: &mut RuntimeContext, room: RoomName, nick: DisplayName) {
    if let Some(prev) = ctx.active_session.take() {
        prev.abort();
    }
    nick.as_str().clone_into(&mut ctx.config.nick);
    if let Err(err) = ctx.store.record_recent_room(&mut ctx.config, room.as_str()) {
        warn!(error = %err, "failed to persist recent room");
    }

    let (ev_tx, mut ev_rx) = mpsc::channel::<MeetEvent>(64);
    let (cmd_tx, cmd_rx) = mpsc::channel::<MeetCommand>(32);
    let session_cfg = MeetSessionConfig::production(room, nick);
    let session = tokio::spawn(run_session(session_cfg, ev_tx, cmd_rx));

    let ui_tx = ctx.tx.clone();
    let forwarder = tokio::spawn(async move {
        while let Some(ev) = ev_rx.recv().await {
            if ui_tx.send(Action::Meet(ev)).await.is_err() {
                break;
            }
        }
    });

    ctx.active_session = Some(SessionHandle {
        session,
        forwarder,
        cmd_tx,
    });
}

fn draw_frame(
    terminal: &mut ratatui::DefaultTerminal,
    state: &AppState,
    full_repaint: bool,
) -> Result<()> {
    let mut out = stdout();
    let _ = execute!(out, BeginSynchronizedUpdate);
    if full_repaint {
        let _ = terminal.clear();
    }
    let result = terminal.draw(|frame| ui::draw(frame, state)).map(|_| ());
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
    match maybe_event {
        Some(Ok(Event::Key(key)))
            if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat)
                && (key.code == KeyCode::F(5)
                    || (key.code == KeyCode::Char('l')
                        && key.modifiers.contains(KeyModifiers::CONTROL))) =>
        {
            LoopEvent::Redraw
        }
        Some(Ok(Event::Key(key)))
            if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) =>
        {
            LoopEvent::Action(Action::Key(normalize_altgr_key(key)))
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
