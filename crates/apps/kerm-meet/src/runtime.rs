//! Async TEA runtime loop connecting terminal events, `kerm-meet-rt`, and Ratatui.

mod handles;
mod hd_video;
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
use kerm_meet_media::{AudioDevices, VoiceSessionConfig, list_audio_devices};
use kerm_meet_rt::{DisplayName, MeetSessionConfig, RoomName};
use kerm_tui::{TerminalEvent, TerminalSession, collect_rect_line_tails, flush_line_tails};
use tokio::{sync::mpsc, time::interval};
use tracing::{info, warn};

use self::{
    handles::{
        SessionHandle, VoiceHandle, disconnect_gracefully, spawn_session_handle,
        spawn_voice_handle, stop_voice_gracefully,
    },
    hd_video::{
        EncodedVideoResult, HdVideoRenderer, clear_inactive_hd_video, flush_hd_video,
        is_hd_video_active,
    },
};
use crate::{
    action::{Action, Effect, reduce},
    config::{ConfigStore, MeetConfig},
    state::{AppState, Overlay, Screen},
    ui,
};

const ACTION_CHANNEL_CAPACITY: usize = 64;

struct RuntimeContext {
    store: ConfigStore,
    config: MeetConfig,
    tx: mpsc::Sender<Action>,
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
    initial_room: Option<String>,
) -> Result<()> {
    let mut session = TerminalSession::enter();
    run_loop(session.terminal_mut(), store, config, initial_room).await
}

fn init_app_state(config: &MeetConfig) -> AppState {
    let mut state = AppState::new(
        config.theme,
        config.nick.clone(),
        config.recent_rooms.clone(),
    );
    state.preferred_input.clone_from(&config.audio_input);
    state.preferred_output.clone_from(&config.audio_output);
    state
}

async fn run_loop(
    terminal: &mut ratatui::DefaultTerminal,
    store: ConfigStore,
    config: MeetConfig,
    initial_room: Option<String>,
) -> Result<()> {
    let (tx, mut rx) = mpsc::channel::<Action>(ACTION_CHANNEL_CAPACITY);
    let mut state = init_app_state(&config);
    let mut ctx = RuntimeContext {
        store,
        config,
        tx: tx.clone(),
        active_session: None,
        active_voice: None,
    };

    if let Some(room) = initial_room {
        let effects = reduce(&mut state, Action::JoinRequested(room));
        dispatch_effects(&mut ctx, effects).await;
    }

    let mut events = EventStream::new();
    let mut tick = interval(Duration::from_millis(150));
    let mut hd_video = HdVideoRenderer::default();
    let mut needs_redraw = true;
    let mut force_full_repaint = false;

    while !state.should_quit {
        let hd_now = is_hd_video_active(&state);
        if clear_inactive_hd_video(&state, &mut hd_video, hd_now) {
            force_full_repaint = true;
            needs_redraw = true;
        }
        if needs_redraw {
            draw_frame(terminal, &mut state, &mut hd_video, force_full_repaint)?;
            force_full_repaint = false;
            needs_redraw = false;
        }
        let event = next_ui_event(&mut rx, &mut events, &mut tick, &mut hd_video, &mut state).await;
        apply_loop_event(
            event,
            &mut state,
            &mut ctx,
            &mut hd_video,
            (&mut needs_redraw, &mut force_full_repaint),
        )
        .await;
    }

    let _ = clear_inactive_hd_video(&state, &mut hd_video, false);
    shutdown_sessions(&mut ctx).await;
    info!("kerm-meet TUI exited cleanly");
    Ok(())
}

async fn shutdown_sessions(ctx: &mut RuntimeContext) {
    if let Some(voice) = ctx.active_voice.take() {
        stop_voice_gracefully(voice).await;
    }
    if let Some(handle) = ctx.active_session.take() {
        disconnect_gracefully(handle).await;
    }
}

async fn apply_loop_event(
    event: LoopEvent,
    state: &mut AppState,
    ctx: &mut RuntimeContext,
    hd_video: &mut HdVideoRenderer,
    flags: (&mut bool, &mut bool),
) {
    let (needs_redraw, force_full_repaint) = flags;
    match event {
        LoopEvent::Action(action) => {
            let effects = reduce(state, action);
            dispatch_effects(ctx, effects).await;
            *needs_redraw = true;
        }
        LoopEvent::HdEncoded(res) => {
            if hd_video.apply_encoded(res) {
                *needs_redraw = true;
            }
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
        dispatch_one_effect(ctx, effect).await;
    }
}

async fn dispatch_one_effect(ctx: &mut RuntimeContext, effect: Effect) {
    match effect {
        Effect::Connect {
            generation,
            room,
            nick,
        } => start_meet_session(ctx, generation, room, nick).await,
        Effect::SendMeetCommand(cmd) => send_meet_cmd(ctx, cmd),
        Effect::DisconnectSession => shutdown_sessions(ctx).await,
        Effect::StartVoice {
            generation,
            offer,
            extdisco,
            input,
            output,
            initial_muted,
            initial_video_constraints,
        } => {
            let cfg = VoiceSessionConfig {
                offer,
                extdisco,
                input_device: input,
                output_device: output,
                initial_muted,
                initial_video_constraints,
            };
            start_voice_session(ctx, generation, cfg).await;
        }
        Effect::SendVoiceCommand(cmd) => send_voice_cmd(ctx, cmd),
        Effect::StopVoice => {
            if let Some(voice) = ctx.active_voice.take() {
                stop_voice_gracefully(voice).await;
            }
        }
        Effect::LoadAudioDevices { generation } => {
            spawn_device_enumeration(generation, ctx.tx.clone());
        }
        Effect::SaveAudioDevices { input, output } => save_audio_devices(ctx, input, output),
        Effect::SaveTheme(preset) => save_theme_preset(ctx, preset),
    }
}

fn send_meet_cmd(ctx: &RuntimeContext, cmd: kerm_meet_rt::MeetCommand) {
    if let Some(handle) = &ctx.active_session
        && let Err(err) = handle.cmd_tx.try_send(cmd)
    {
        warn!(error = %err, "failed to enqueue Meet signaling command");
    }
}

fn send_voice_cmd(ctx: &RuntimeContext, cmd: kerm_meet_media::VoiceCommand) {
    if let Some(voice) = &ctx.active_voice
        && let Err(err) = voice.cmd_tx.try_send(cmd)
    {
        warn!(error = %err, "failed to enqueue Meet voice command");
    }
}

fn save_audio_devices(ctx: &mut RuntimeContext, input: Option<String>, output: Option<String>) {
    ctx.config.audio_input = input;
    ctx.config.audio_output = output;
    if let Err(err) = ctx.store.save_config(&ctx.config) {
        warn!(error = %err, "failed to persist audio device selection");
    }
}

fn save_theme_preset(ctx: &mut RuntimeContext, preset: kerm_tui::ThemePreset) {
    ctx.config.theme = preset;
    if let Err(err) = ctx.store.save_config(&ctx.config) {
        warn!(error = %err, "failed to persist theme preset");
    }
}

async fn start_voice_session(
    ctx: &mut RuntimeContext,
    generation: u64,
    voice_cfg: VoiceSessionConfig,
) {
    if let Some(prev) = ctx.active_voice.take() {
        stop_voice_gracefully(prev).await;
    }
    ctx.active_voice = Some(spawn_voice_handle(voice_cfg, generation, ctx.tx.clone()));
}

fn spawn_device_enumeration(generation: u64, ui_tx: mpsc::Sender<Action>) {
    tokio::spawn(async move {
        let devices = match tokio::task::spawn_blocking(list_audio_devices).await {
            Ok(devices) => devices,
            Err(err) => {
                warn!(
                    error = %err,
                    "audio device enumeration task failed; returning empty list"
                );
                AudioDevices::default()
            }
        };
        if ui_tx
            .send(Action::AudioDevicesLoaded {
                generation,
                devices,
            })
            .await
            .is_err()
        {
            tracing::debug!("UI channel closed before audio device list could be delivered");
        }
    });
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

fn draw_frame(
    terminal: &mut ratatui::DefaultTerminal,
    state: &mut AppState,
    hd_video: &mut HdVideoRenderer,
    full_repaint: bool,
) -> Result<()> {
    let mut out = stdout();
    if let Err(err) = execute!(out, BeginSynchronizedUpdate) {
        warn!(error = %err, "failed to begin synchronized terminal update");
    }
    if full_repaint && let Err(err) = terminal.clear() {
        warn!(error = %err, "failed to clear terminal before full repaint");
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
        flush_hd_video(state, hd_video, &mut out, full_repaint);
    }
    if let Err(err) = execute!(out, EndSynchronizedUpdate) {
        warn!(error = %err, "failed to end synchronized terminal update");
    }
    result?;
    Ok(())
}

async fn next_ui_event(
    rx: &mut mpsc::Receiver<Action>,
    events: &mut EventStream,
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
