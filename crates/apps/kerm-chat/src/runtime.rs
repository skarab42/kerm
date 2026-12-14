//! Async TEA runtime loop connecting terminal events, `kchat-api`, `kchat-realtime`, and Ratatui.

mod api_tasks;
#[cfg(test)]
mod bookmark_tests;
mod config_effects;
mod context;
mod dm_tasks;
mod draft_tasks;
#[cfg(test)]
mod draft_tests;
mod effects;
mod error_map;
mod hd_preview;
mod media_tasks;
mod mutation_tasks;
mod render_fix;
mod search_tasks;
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
    TerminalEvent, TerminalSession, ThemePreset, ThemeRegistry, drain_wheel_burst,
    poll_ready_terminal_event, wheel_scroll_direction,
};
use rust_i18n::t;
use tokio::sync::mpsc;
use tracing::{info, warn};

#[cfg(test)]
use self::{context::RefreshCoalescer, render_fix::collect_chat_line_tails};
use self::{
    context::{RealtimeHandle, RuntimeContext, UiTickTimer},
    effects::dispatch_effects,
    error_map::{
        auth_failed_action, load_error_to_action, load_error_to_action_with, unauthorized_action,
    },
    hd_preview::{HdPreviewCache, flush_hd_preview, is_hd_preview_active},
    media_tasks::PreviewFrameTimer,
    render_fix::collect_frame_fixes,
    session_effects::spawn_workspace_load,
};
use crate::{
    action::{Action, Effect, MediaAction, reduce},
    config::{ConfigStore, UserConfig},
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
    theme_registry: ThemeRegistry,
    initial_token: Option<String>,
) -> Result<()> {
    let mut session = TerminalSession::enter_with_mouse(user_config.ui.mouse_capture)?;
    let (state, ctx, rx) =
        init_runtime_session(store, user_config, theme_registry, initial_token.as_deref());
    run_loop(&mut session, state, ctx, rx).await
}

async fn run_loop(
    session: &mut TerminalSession,
    mut state: AppState,
    mut ctx: RuntimeContext,
    mut rx: mpsc::Receiver<Action>,
) -> Result<()> {
    let mut events = EventStream::new();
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
            draw_frame(session, &state, force_full_repaint, &mut preview.hd)?;
            preview.hd.was_active = hd_now;
            (force_full_repaint, needs_redraw) = (false, false);
        }
        let next = if let Some(ev) = pending_event.take() {
            ev
        } else {
            let interval = tick.sync(state.needs_tick());
            preview.frame_timer.sync(state.animated_preview_frame());
            next_ui_event(&mut rx, &mut events, interval, &mut state, &mut preview).await
        };
        match next {
            LoopEvent::Action(action) => {
                let (pending, redraw) = handle_action(session, &mut state, &mut ctx, action);
                pending_event = pending;
                force_full_repaint |= redraw;
                needs_redraw = true;
            }
            LoopEvent::Redraw => (force_full_repaint, needs_redraw) = (true, true),
            LoopEvent::HdFrameReady => needs_redraw = true,
            LoopEvent::Ignore => {}
        }
    }

    preview
        .hd
        .clear_if_deactivated(&mut stdout(), state.graphics_protocol, false);
    draft_tasks::flush_and_drain_drafts(&mut ctx, &mut state, rx).await;
    info!("kerm-chat TUI exited cleanly");
    Ok(())
}

fn init_runtime_session(
    store: ConfigStore,
    user_config: UserConfig,
    theme_registry: ThemeRegistry,
    initial_token: Option<&str>,
) -> (AppState, RuntimeContext, mpsc::Receiver<Action>) {
    let env_display = store.env_path().display().to_string();
    let (tx, rx) = mpsc::channel::<Action>(ACTION_CHANNEL_CAPACITY);
    let (mut state, api) = build_initial_state(
        &env_display,
        initial_token,
        user_config.workspace.clone(),
        &tx,
    );
    state.auth_backend = user_config.auth.backend;
    if let crate::state::Screen::Onboarding(onboarding) = &mut state.screen {
        onboarding.storage =
            crate::state::OnboardingStorage::from_backend(user_config.auth.backend);
    }
    state.theme_registry = theme_registry;
    state.apply_theme_name(&user_config.ui.theme);
    state.mouse_capture = MouseCapture::from_bool(user_config.ui.mouse_capture);
    state.keymap_file = kerm_tui::KeymapFile::load(&store.keymap_path());
    state.apply_keymap(user_config.ui.keymap);
    state.notifications = user_config.notifications;
    state.notify_caps = kerm_tui::NotifyCapabilities::from_env();
    if user_config.hide_muted {
        state.muted_visibility = MutedVisibility::Hidden;
    }
    state.seed_command_history(store.load_command_history());
    state.seed_collapsed_sections(user_config.collapsed_sections.clone());
    state.update_check = user_config.ui.update_check;
    let update_state_path = kerm_tui::UiConfigStore::kerm_paths(&store).update_state_path();
    if let Some(changelog) =
        kerm_core::update::take_startup_changelog(&update_state_path, env!("CARGO_PKG_VERSION"))
    {
        state.open_overlay(crate::state::Overlay::WhatsNew(
            kerm_tui::WhatsNewModalState::new(changelog.version, changelog.body),
        ));
    }
    kerm_core::update::spawn_passive_update_check(
        ("kerm-chat", env!("CARGO_PKG_VERSION")),
        update_state_path,
        user_config.ui.update_check,
        tx.clone(),
        |ev| Action::Workspace(crate::action::WorkspaceAction::Update(ev)),
    );
    let ctx = RuntimeContext::new(api, store, user_config, tx, state.notify_caps);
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
            ui::draw(frame, state);
            collect_frame_fixes(frame.buffer_mut(), state)
        },
        |fixes, terminal, out| {
            fixes.flush(terminal.backend_mut(), out);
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
) -> (Option<LoopEvent>, bool) {
    let direction = match &action {
        Action::Mouse(mouse) => wheel_scroll_direction(mouse.kind),
        _ => None,
    };
    let mut effects = reduce(state, action);
    let pending = coalesce_wheel_burst(state, &mut effects, direction, poll_ready_terminal_event);
    let redraw = effects
        .iter()
        .any(|e| matches!(e, Effect::Session(crate::action::SessionEffect::Redraw)));
    dispatch_effects(Some(session), ctx, state, effects);
    (pending, redraw)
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
        TerminalEvent::FocusGained => LoopEvent::Action(Action::FocusChanged(true)),
        TerminalEvent::FocusLost => LoopEvent::Action(Action::FocusChanged(false)),
        TerminalEvent::Redraw => LoopEvent::Redraw,
        TerminalEvent::Quit => {
            state.should_quit = true;
            LoopEvent::Ignore
        }
        TerminalEvent::Ignore => LoopEvent::Ignore,
    }
}

fn build_initial_state(
    env_display: &str,
    initial_token: Option<&str>,
    preferred_workspace: Option<String>,
    tx: &mpsc::Sender<Action>,
) -> (AppState, Option<ChatClient>) {
    let default_preset = ThemePreset::default();
    let Some(raw) = initial_token else {
        return (
            AppState::onboarding(default_preset, env_display.to_owned(), None),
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
                    AppState::onboarding(default_preset, env_display.to_owned(), Some(msg)),
                    None,
                )
            },
            |api| {
                let state = AppState::new(default_preset);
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
