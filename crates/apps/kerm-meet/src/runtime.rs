//! Async TEA runtime loop connecting terminal events, `kerm-meet-rt`, and Ratatui.

mod devices;
mod effects;
mod handles;
mod hd_video;
#[cfg(test)]
mod tests;

use std::io::stdout;

use color_eyre::Result;
use crossterm::event::{Event, EventStream};
use futures_util::StreamExt;
use kerm_tui::{
    FrameFixes, KeymapFile, NotifyCapabilities, TerminalEvent, TerminalSession, UI_TICK_INTERVAL,
    clear_hd_on_deactivate, drain_wheel_burst, poll_ready_terminal_event, wheel_scroll_direction,
};
use tokio::{
    sync::mpsc,
    time::{MissedTickBehavior, interval},
};
use tracing::info;

#[cfg(test)]
use self::handles::spawn_session_handle;
use self::{
    effects::{dispatch_effects, init_meet_updates, shutdown_sessions},
    handles::{SessionHandle, VoiceHandle},
    hd_video::{EncodedVideoResult, HdVideoRenderer, flush_hd_video, is_hd_video_active},
};
use crate::{
    action::{Action, reduce},
    config::{ConfigStore, MeetConfig},
    state::{AppState, Overlay, Screen},
    ui,
};

const ACTION_CHANNEL_CAPACITY: usize = 64;

struct RuntimeContext {
    store: ConfigStore,
    config: MeetConfig,
    notify_caps: NotifyCapabilities,
    tx: mpsc::Sender<Action>,
    session_generation: u64,
    active_session: Option<SessionHandle>,
    active_voice: Option<VoiceHandle>,
}

enum LoopEvent {
    Action(Action),
    HdEncoded(EncodedVideoResult),
    Redraw,
    Ignore,
}

/// Runs the interactive `kerm-meet` TUI event loop.
pub(crate) async fn run(
    store: ConfigStore,
    config: MeetConfig,
    theme_registry: kerm_tui::ThemeRegistry,
    initial_room: Option<String>,
) -> Result<()> {
    let mut session = TerminalSession::enter_with_mouse(config.ui.mouse_capture)?;
    run_loop(&mut session, store, config, theme_registry, initial_room).await
}

async fn init_runtime_session(
    store: ConfigStore,
    config: MeetConfig,
    theme_registry: kerm_tui::ThemeRegistry,
    initial_room: Option<String>,
) -> (AppState, RuntimeContext, mpsc::Receiver<Action>) {
    let (tx, rx) = mpsc::channel::<Action>(ACTION_CHANNEL_CAPACITY);
    let notify_caps = NotifyCapabilities::from_env();
    let mut state = AppState::new(
        kerm_tui::ThemePreset::default(),
        config.nick.clone(),
        config.recent_rooms.clone(),
    );
    state.theme_registry = theme_registry;
    state.apply_theme_name(&config.ui.theme);
    state.keymap_file = KeymapFile::load(&store.keymap_path());
    state.apply_keymap(config.ui.keymap);
    state.notify_caps = notify_caps;
    state.notifications = config.notifications;
    state.preferred_input.clone_from(&config.audio_input);
    state.preferred_output.clone_from(&config.audio_output);
    state.preferred_camera.clone_from(&config.camera_device);
    init_meet_updates(&mut state, &store, config.ui.update_check, &tx);
    let mut ctx = RuntimeContext {
        store,
        config,
        notify_caps,
        tx,
        session_generation: state.session_generation,
        active_session: None,
        active_voice: None,
    };
    if let Some(room) = initial_room {
        let effects = reduce(&mut state, Action::JoinRequested(room));
        dispatch_effects(&mut ctx, effects).await;
    }
    if let Some(title_effect) = crate::action::sync_window_title(&mut state) {
        dispatch_effects(&mut ctx, vec![title_effect]).await;
    }
    (state, ctx, rx)
}

async fn run_loop(
    session: &mut TerminalSession,
    store: ConfigStore,
    config: MeetConfig,
    theme_registry: kerm_tui::ThemeRegistry,
    initial_room: Option<String>,
) -> Result<()> {
    let (mut state, mut ctx, mut rx) =
        init_runtime_session(store, config, theme_registry, initial_room).await;
    let mut events = UiEventStream::Terminal(EventStream::new());
    let mut tick = UiTickTimer::new();
    let mut hd_video = HdVideoRenderer::default();
    let mut needs_redraw = true;
    let mut force_full_repaint = false;
    let mut pending_event: Option<LoopEvent> = None;

    while !state.should_quit {
        let hd_now = is_hd_video_active(&state);
        if clear_hd_on_deactivate(
            &mut stdout(),
            state.graphics_protocol,
            &mut hd_video.was_active,
            hd_now,
        ) {
            hd_video.clear();
            force_full_repaint = true;
            needs_redraw = true;
        }
        if needs_redraw {
            draw_frame(session, &state, &mut hd_video, force_full_repaint)?;
            force_full_repaint = false;
            needs_redraw = false;
        }
        let event = match pending_event.take() {
            Some(ev) => ev,
            None => poll_ui_event(&mut rx, &mut events, &mut tick, &mut hd_video, &mut state).await,
        };
        pending_event = apply_loop_event(
            event,
            &mut state,
            &mut ctx,
            &mut hd_video,
            (&mut needs_redraw, &mut force_full_repaint),
        )
        .await;
    }

    clear_hd_on_deactivate(
        &mut stdout(),
        state.graphics_protocol,
        &mut hd_video.was_active,
        false,
    );
    shutdown_sessions(&mut ctx).await;
    info!("kerm-meet TUI exited cleanly");
    Ok(())
}

async fn apply_loop_event(
    event: LoopEvent,
    state: &mut AppState,
    ctx: &mut RuntimeContext,
    hd_video: &mut HdVideoRenderer,
    flags: (&mut bool, &mut bool),
) -> Option<LoopEvent> {
    let (needs_redraw, force_full_repaint) = flags;
    match event {
        LoopEvent::Action(action) => {
            let direction = match &action {
                Action::Mouse(mouse) => wheel_scroll_direction(mouse.kind),
                _ => None,
            };
            let mut effects = reduce(state, action);
            let pending = direction.and_then(|dir| {
                drain_wheel_burst(dir, poll_ready_terminal_event, |mouse| {
                    effects.extend(reduce(state, Action::Mouse(mouse)));
                })
                .map(|ev| terminal_event_to_loop(ev, state))
            });
            if effects
                .iter()
                .any(|e| matches!(e, crate::action::Effect::Redraw))
            {
                *force_full_repaint = true;
            }
            dispatch_effects(ctx, effects).await;
            *needs_redraw = true;
            pending
        }
        LoopEvent::HdEncoded(res) => {
            if hd_video.apply_encoded(res) {
                *needs_redraw = true;
            }
            None
        }
        LoopEvent::Redraw => {
            *force_full_repaint = true;
            *needs_redraw = true;
            None
        }
        LoopEvent::Ignore => None,
    }
}

fn draw_frame(
    session: &mut TerminalSession,
    state: &AppState,
    hd_video: &mut HdVideoRenderer,
    full_repaint: bool,
) -> Result<()> {
    session.draw_synchronized(
        full_repaint,
        |frame| {
            let mut fixes = FrameFixes::default();
            ui::draw(frame, state);
            if state.overlay != Overlay::None {
                fixes.collect_modal_fixes(frame.buffer_mut(), state.layout.get().overlay_modal);
            } else if state.screen == Screen::Room {
                fixes.collect_line_tails(frame.buffer_mut(), state.layout.get().chat_area);
            }
            fixes
        },
        |fixes, terminal, out| {
            fixes.flush(terminal.backend_mut(), out);
            flush_hd_video(state, hd_video, out, full_repaint);
        },
    )?;
    Ok(())
}

enum UiEventStream {
    Terminal(EventStream),
    #[cfg(test)]
    Pending,
}

impl UiEventStream {
    async fn next(&mut self) -> Option<std::io::Result<Event>> {
        match self {
            Self::Terminal(stream) => stream.next().await,
            #[cfg(test)]
            Self::Pending => std::future::pending().await,
        }
    }
}

struct UiTickTimer {
    interval: tokio::time::Interval,
    armed: bool,
}

impl UiTickTimer {
    fn new() -> Self {
        let mut interval = interval(UI_TICK_INTERVAL);
        interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
        Self {
            interval,
            armed: false,
        }
    }

    fn sync(&mut self, needs_tick: bool) -> &mut tokio::time::Interval {
        if !std::mem::replace(&mut self.armed, needs_tick) && needs_tick {
            self.interval.reset();
        }
        &mut self.interval
    }
}

async fn poll_ui_event(
    rx: &mut mpsc::Receiver<Action>,
    events: &mut UiEventStream,
    tick: &mut UiTickTimer,
    hd_video: &mut HdVideoRenderer,
    state: &mut AppState,
) -> LoopEvent {
    let interval = tick.sync(state.needs_tick());
    next_ui_event(rx, events, interval, hd_video, state).await
}

async fn next_ui_event(
    rx: &mut mpsc::Receiver<Action>,
    events: &mut UiEventStream,
    tick: &mut tokio::time::Interval,
    hd_video: &mut HdVideoRenderer,
    state: &mut AppState,
) -> LoopEvent {
    tokio::select! {
        maybe_action = rx.recv() => maybe_action.map_or(LoopEvent::Ignore, LoopEvent::Action),
        maybe_hd = hd_video.recv_encoded() => maybe_hd.map_or(LoopEvent::Ignore, LoopEvent::HdEncoded),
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
        TerminalEvent::FocusGained => LoopEvent::Action(Action::FocusChanged(true)),
        TerminalEvent::FocusLost => LoopEvent::Action(Action::FocusChanged(false)),
        TerminalEvent::Ignore => LoopEvent::Ignore,
    }
}
