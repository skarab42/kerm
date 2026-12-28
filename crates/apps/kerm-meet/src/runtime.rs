//! Async TEA runtime loop connecting terminal events, `kerm-meet-rt`, and Ratatui.

mod bootstrap;
mod devices;
mod effects;
mod endpoints;
mod handles;
mod hd_video;
mod media;
mod mock_media;
#[cfg(test)]
mod tests;

use std::{io::stdout, path::PathBuf};

use color_eyre::Result;
use futures_util::StreamExt;
use kerm_core::BearerToken;
use kerm_tui::{
    FrameFixes, NotifyCapabilities, TerminalEvent, TerminalSession, UI_TICK_INTERVAL,
    clear_hd_on_deactivate, drain_wheel_burst,
    event::{Event, EventStream},
    poll_ready_terminal_event, wheel_scroll_direction,
};
use tokio::{
    sync::mpsc,
    time::{MissedTickBehavior, interval},
};
use tracing::info;

#[cfg(test)]
use self::handles::spawn_session_handle;
pub(crate) use self::{bootstrap::LaunchOptions, endpoints::EndpointOverrides};
use self::{
    bootstrap::init_runtime_session,
    effects::{dispatch_effects, shutdown_sessions},
    handles::{LocalPreviewHandle, SessionHandle, VoiceHandle},
    hd_video::{EncodedVideoResult, HdVideoRenderer, flush_hd_video, is_hd_video_active},
    mock_media::{MockMediaHandle, MockParticipant},
};
use crate::{
    action::{Action, reduce},
    config::{ConfigStore, MeetConfig},
    state::{AppState, Overlay},
    ui,
};

const ACTION_CHANNEL_CAPACITY: usize = 64;

struct RuntimeContext {
    store: ConfigStore,
    config: MeetConfig,
    endpoints: EndpointOverrides,
    mock_video_dir: Option<PathBuf>,
    notify_caps: NotifyCapabilities,
    progress: kerm_tui::ProgressTracker,
    tx: mpsc::Sender<Action>,
    session_generation: u64,
    voice_generation: u64,
    video_muted: bool,
    active_session: Option<SessionHandle>,
    active_voice: Option<VoiceHandle>,
    local_preview: Option<LocalPreviewHandle>,
    mock_media: Option<MockMediaHandle>,
    pending_initial_jwt: Option<BearerToken>,
    #[cfg(test)]
    fake_io: bool,
    #[cfg(test)]
    last_connect_jwt: Option<String>,
}

enum LoopEvent {
    Action(Action),
    HdEncoded(EncodedVideoResult),
    Redraw,
    Ignore,
}

/// Runs the interactive `kerm-meet` TUI event loop.
#[expect(
    clippy::future_not_send,
    reason = "termina 0.3 EventStream filter lacks + Send + Sync; TUI loop runs on main thread"
)]
pub(crate) async fn run(
    store: ConfigStore,
    config: MeetConfig,
    registries: (kerm_tui::ThemeRegistry, kerm_tui::KeymapRegistry),
    launch: LaunchOptions,
) -> Result<()> {
    let mut session = TerminalSession::enter_with_options(kerm_tui::TerminalOptions {
        mouse_capture: config.tui.mouse_capture,
        reduced_motion: kerm_tui::resolve_reduced_motion(
            config.ui.reduced_motion,
            kerm_tui::reduced_motion(),
        ),
    })?;
    run_loop(&mut session, store, config, registries, launch).await
}

#[expect(
    clippy::future_not_send,
    reason = "termina 0.3 EventStream filter lacks + Send + Sync; TUI loop runs on main thread"
)]
async fn run_loop(
    session: &mut TerminalSession,
    store: ConfigStore,
    config: MeetConfig,
    registries: (kerm_tui::ThemeRegistry, kerm_tui::KeymapRegistry),
    launch: LaunchOptions,
) -> Result<()> {
    let (mut state, mut ctx, mut rx) =
        init_runtime_session(store, config, registries, launch).await;
    let reader = session.event_reader();
    let mut events = UiEventStream::Terminal(session.event_stream());
    let mut tick = UiTickTimer::new();
    let mut hd_video = HdVideoRenderer::default();
    let (mut needs_redraw, mut force_full_repaint) = (true, false);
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
            (force_full_repaint, needs_redraw) = (true, true);
        }
        if needs_redraw {
            draw_frame(session, &state, &mut hd_video, force_full_repaint)?;
            (force_full_repaint, needs_redraw) = (false, false);
        }
        let event = match pending_event.take() {
            Some(ev) => ev,
            None => poll_ui_event(&mut rx, &mut events, &mut tick, &mut hd_video, &mut state).await,
        };
        pending_event = apply_loop_event(
            event,
            (&mut state, &mut ctx),
            (&reader, &mut hd_video),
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
    app: (&mut AppState, &mut RuntimeContext),
    io_ctx: (&kerm_tui::event::EventReader, &mut HdVideoRenderer),
    flags: (&mut bool, &mut bool),
) -> Option<LoopEvent> {
    let (state, ctx) = app;
    let (reader, hd_video) = io_ctx;
    let (needs_redraw, force_full_repaint) = flags;
    match event {
        LoopEvent::Action(action) => {
            let direction = match &action {
                Action::Mouse(mouse) => wheel_scroll_direction(mouse.kind),
                _ => None,
            };
            let mut effects = reduce(state, action);
            let pending = direction.and_then(|dir| {
                drain_wheel_burst(
                    dir,
                    || poll_ready_terminal_event(reader),
                    |mouse| {
                        effects.extend(reduce(state, Action::Mouse(mouse)));
                    },
                )
                .map(|ev| terminal_event_to_loop(ev, state))
            });
            if effects
                .iter()
                .any(|e| matches!(e, crate::action::Effect::Redraw))
            {
                *force_full_repaint = true;
            }
            ctx.voice_generation = state.voice_generation;
            ctx.video_muted = state.local_media.video_muted;
            dispatch_effects(ctx, effects).await;
            if let Some(mock) = &ctx.mock_media {
                mock.sync_participants(MockParticipant::from_state(state));
            }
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
    session.sync_background(state.theme.surface_base);
    session.draw_synchronized(
        full_repaint,
        |frame| {
            let mut fixes = FrameFixes::default();
            ui::draw(frame, state);
            let buf = frame.buffer_mut();
            if state.overlay == Overlay::None {
                fixes.collect_line_tails(buf, buf.area);
            } else {
                fixes.collect_modal_fixes(buf, state.layout.get().overlay_modal);
            }
            fixes.strip_tails(buf);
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
    #[expect(
        clippy::future_not_send,
        reason = "termina 0.3 EventStream filter lacks + Send + Sync; TUI loop runs on main thread"
    )]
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

#[expect(
    clippy::future_not_send,
    reason = "termina 0.3 EventStream filter lacks + Send + Sync; TUI loop runs on main thread"
)]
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

#[expect(
    clippy::future_not_send,
    reason = "termina 0.3 EventStream filter lacks + Send + Sync; TUI loop runs on main thread"
)]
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
    let action = match event {
        TerminalEvent::Key(key) => Action::Key(key),
        TerminalEvent::Mouse(mouse) => Action::Mouse(mouse),
        TerminalEvent::Paste(text) => Action::Paste(text),
        TerminalEvent::FocusGained => Action::FocusChanged(true),
        TerminalEvent::FocusLost => Action::FocusChanged(false),
        TerminalEvent::ColorSchemeChanged(mode) => {
            tracing::debug!(?mode, "terminal reported color scheme change");
            Action::ColorSchemeChanged(mode)
        }
        TerminalEvent::Redraw => return LoopEvent::Redraw,
        TerminalEvent::Quit => {
            state.should_quit = true;
            return LoopEvent::Ignore;
        }
        TerminalEvent::Ignore => return LoopEvent::Ignore,
    };
    LoopEvent::Action(action)
}
