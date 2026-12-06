//! Async TEA runtime loop connecting terminal events, `kchat-api`, `kchat-realtime`, and Ratatui.

use std::{
    collections::HashSet,
    io::stdout,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use color_eyre::Result;
use crossterm::{
    event::{DisableBracketedPaste, EnableBracketedPaste, Event, EventStream, KeyEventKind},
    execute,
};
use futures_util::StreamExt;
use kchat_api::{BearerToken, KchatClient};
use kchat_realtime::{PusherConfig, RealtimeCommand, WorkspaceSubscription, run_session};
use rust_i18n::t;
use tokio::{sync::mpsc, task::JoinHandle, time::interval};
use tracing::{info, warn};
use uuid::Uuid;

use crate::{
    action::{Action, Effect, reduce},
    config::{ConfigStore, UserConfig},
    loader::{
        LoadError, load_channel_posts, load_workspace, mark_channel_viewed, refresh_channels,
        refresh_statuses, send_post,
    },
    state::AppState,
    theme::ThemePreset,
    ui,
};

const ACTION_CHANNEL_CAPACITY: usize = 64;
const REALTIME_CHANNEL_CAPACITY: usize = 64;

/// RAII guard ensuring bracketed paste mode is disabled even on panic unwind.
struct BracketedPasteGuard;

impl BracketedPasteGuard {
    fn enable() -> Self {
        let _ = execute!(stdout(), EnableBracketedPaste);
        Self
    }
}

impl Drop for BracketedPasteGuard {
    fn drop(&mut self) {
        let _ = execute!(stdout(), DisableBracketedPaste);
    }
}

/// Owns both the Pusher session task and its event-forwarding task, aborting both on drop.
struct RealtimeHandle {
    session: JoinHandle<()>,
    forwarder: JoinHandle<()>,
}

impl Drop for RealtimeHandle {
    fn drop(&mut self) {
        self.session.abort();
        self.forwarder.abort();
    }
}

/// RAII flag guard that clears an in-flight atomic coalescing bit when a task completes or aborts.
struct InFlightGuard(Arc<AtomicBool>);

impl InFlightGuard {
    fn try_acquire(flag: &Arc<AtomicBool>) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self(Arc::clone(flag)))
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

struct RuntimeContext {
    api: Option<KchatClient>,
    store: ConfigStore,
    user_config: UserConfig,
    tx: mpsc::Sender<Action>,
    realtime: Option<RealtimeHandle>,
    realtime_cmd_tx: Option<mpsc::Sender<RealtimeCommand>>,
    channels_refresh_in_flight: Arc<AtomicBool>,
    statuses_refresh_in_flight: Arc<AtomicBool>,
}

enum LoopEvent {
    Action(Action),
    Redraw,
    Ignore,
}

/// Runs the interactive TUI event loop (starting on onboarding if no valid token is available).
pub(crate) async fn run(
    store: ConfigStore,
    user_config: UserConfig,
    initial_token: Option<String>,
) -> Result<()> {
    let mut terminal = ratatui::init();
    let paste_guard = BracketedPasteGuard::enable();

    let result = run_loop(&mut terminal, store, user_config, initial_token).await;

    drop(paste_guard);
    ratatui::restore();
    result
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

    let mut ctx = RuntimeContext {
        api,
        store,
        user_config,
        tx,
        realtime: None,
        realtime_cmd_tx: None,
        channels_refresh_in_flight: Arc::new(AtomicBool::new(false)),
        statuses_refresh_in_flight: Arc::new(AtomicBool::new(false)),
    };
    let mut events = EventStream::new();
    let mut tick = interval(Duration::from_secs(1));
    let mut needs_redraw = true;

    while !state.should_quit {
        if needs_redraw {
            terminal.draw(|frame| ui::draw(frame, &state))?;
            needs_redraw = false;
        }
        match next_ui_event(&mut rx, &mut events, &mut tick, &mut state).await {
            LoopEvent::Action(action) => {
                let effects = reduce(&mut state, action);
                dispatch_effects(&mut ctx, &state, effects);
                needs_redraw = true;
            }
            LoopEvent::Redraw => needs_redraw = true,
            LoopEvent::Ignore => {}
        }
    }

    info!("kirck TUI exited cleanly");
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
        _ = tick.tick(), if !state.typing_users.is_empty() => LoopEvent::Action(Action::Tick),
        maybe_event = events.next() => map_terminal_event(maybe_event, state),
    }
}

fn map_terminal_event(
    maybe_event: Option<std::io::Result<Event>>,
    state: &mut AppState,
) -> LoopEvent {
    match maybe_event {
        Some(Ok(Event::Key(key))) if key.kind == KeyEventKind::Press => {
            LoopEvent::Action(Action::Key(key))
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
) -> (AppState, Option<KchatClient>) {
    let Some(raw) = initial_token else {
        return (
            AppState::onboarding(preset, env_display.to_owned(), None),
            None,
        );
    };

    BearerToken::parse(raw)
        .and_then(|token| KchatClient::new(&token))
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
                spawn_workspace_load(
                    api.clone(),
                    preferred_workspace,
                    env_display.to_owned(),
                    tx.clone(),
                );
                (AppState::new(preset), Some(api))
            },
        )
}

fn spawn_workspace_load(
    api: KchatClient,
    preferred_workspace: Option<String>,
    env_path_display: String,
    tx: mpsc::Sender<Action>,
) {
    tokio::spawn(async move {
        let action = match load_workspace(&api, preferred_workspace.as_deref()).await {
            Ok(snapshot) => Action::WorkspaceLoaded(Box::new(snapshot)),
            Err(err) => load_error_to_action(err, env_path_display, None, None),
        };
        let _ = tx.send(action).await;
    });
}

fn load_error_to_action(
    err: LoadError,
    env_path_display: String,
    channel_id: Option<Uuid>,
    request_id: Option<u64>,
) -> Action {
    if err.is_unauthorized {
        Action::AuthFailed {
            reason: err.message,
            env_path_display,
        }
    } else {
        Action::ApiError {
            channel_id,
            request_id,
            message: err.message,
        }
    }
}

fn dispatch_effects(ctx: &mut RuntimeContext, state: &AppState, effects: Vec<Effect>) {
    let known_users: HashSet<Uuid> = state.users.keys().copied().collect();
    let me_id = state.me.as_ref().map(|m| m.id);
    for effect in effects {
        dispatch_one_effect(ctx, effect, me_id, &known_users);
    }
}

fn dispatch_one_effect(
    ctx: &mut RuntimeContext,
    effect: Effect,
    me_id: Option<Uuid>,
    known_users: &HashSet<Uuid>,
) {
    match effect {
        Effect::ConnectWithToken { token, save_token } => {
            handle_connect_effect(ctx, token, save_token);
        }
        Effect::StartRealtime(sub) => start_realtime_session(ctx, sub),
        Effect::StopRealtime => stop_realtime_session(ctx),
        Effect::WatchChannel {
            subdomain,
            channel_id,
        } => send_realtime_cmd(
            ctx,
            RealtimeCommand::WatchChannel {
                subdomain,
                channel_id,
            },
        ),
        Effect::SendTyping {
            channel_id,
            user_id,
        } => send_realtime_cmd(
            ctx,
            RealtimeCommand::SendTyping {
                channel_id,
                user_id,
            },
        ),
        Effect::SwitchWorkspace { subdomain } => handle_switch_workspace(ctx, &subdomain),
        Effect::SaveTheme(preset) => handle_save_theme(ctx, preset),
        other => dispatch_api_effect(ctx, other, me_id, known_users),
    }
}

fn handle_switch_workspace(ctx: &mut RuntimeContext, subdomain: &kchat_api::Subdomain) {
    stop_realtime_session(ctx);
    ctx.user_config.workspace = Some(subdomain.as_str().to_owned());
    if let Err(err) = ctx.store.save_config(&ctx.user_config) {
        warn!(error = %err, "failed to persist workspace switch to config.toml");
    }
    let Some(api) = ctx.api.clone() else {
        return;
    };
    spawn_workspace_load(
        api,
        ctx.user_config.workspace.clone(),
        ctx.store.env_path().display().to_string(),
        ctx.tx.clone(),
    );
}

fn handle_save_theme(ctx: &mut RuntimeContext, preset: ThemePreset) {
    ctx.user_config.theme = preset;
    if let Err(err) = ctx.store.save_config(&ctx.user_config) {
        warn!(error = %err, "failed to persist theme change to config.toml");
    }
}

fn dispatch_api_effect(
    ctx: &RuntimeContext,
    effect: Effect,
    me_id: Option<Uuid>,
    known_users: &HashSet<Uuid>,
) {
    match effect {
        Effect::LoadChannelPosts {
            subdomain,
            channel_id,
            request_id,
            reset_scroll,
        } => {
            let params = PostLoadParams {
                subdomain,
                channel_id,
                request_id,
                reset_scroll,
            };
            spawn_load_posts(ctx, params, known_users);
        }
        Effect::LoadOlderPosts {
            subdomain,
            channel_id,
            before,
            request_id,
        } => {
            let params = OlderPostsParams {
                subdomain,
                channel_id,
                before,
                request_id,
            };
            spawn_load_older_posts(ctx, params, known_users);
        }
        Effect::SendMessage {
            subdomain,
            channel_id,
            message,
        } => spawn_send_message(ctx, subdomain, channel_id, message),
        Effect::RefreshChannels { subdomain, team_id } => {
            spawn_refresh_channels(ctx, subdomain, team_id, me_id, known_users);
        }
        Effect::RefreshStatuses {
            subdomain,
            user_ids,
        } => spawn_refresh_statuses(ctx, subdomain, user_ids),
        Effect::MarkChannelViewed {
            subdomain,
            channel_id,
            post_id,
        } => spawn_mark_viewed(ctx, subdomain, channel_id, post_id),
        _ => {}
    }
}

fn start_realtime_session(ctx: &mut RuntimeContext, sub: WorkspaceSubscription) {
    stop_realtime_session(ctx);
    let Some(api) = ctx.api.clone() else {
        return;
    };

    let tx_actions = ctx.tx.clone();
    let (cmd_tx, mut cmd_rx) = mpsc::channel(REALTIME_CHANNEL_CAPACITY);
    let (rt_tx, mut rt_rx) = mpsc::channel(REALTIME_CHANNEL_CAPACITY);
    ctx.realtime_cmd_tx = Some(cmd_tx);

    let config = PusherConfig::new(vec![sub]);
    let session = tokio::spawn(async move {
        run_session(&api, &config, &rt_tx, &mut cmd_rx).await;
    });
    let forwarder = tokio::spawn(async move {
        while let Some(event) = rt_rx.recv().await {
            if tx_actions.send(Action::Realtime(event)).await.is_err() {
                break;
            }
        }
    });
    ctx.realtime = Some(RealtimeHandle { session, forwarder });
}

fn stop_realtime_session(ctx: &mut RuntimeContext) {
    ctx.realtime = None;
    ctx.realtime_cmd_tx = None;
}

fn send_realtime_cmd(ctx: &RuntimeContext, cmd: RealtimeCommand) {
    if let Some(cmd_tx) = &ctx.realtime_cmd_tx
        && let Err(err) = cmd_tx.try_send(cmd)
    {
        warn!(error = %err, "failed to enqueue realtime command");
    }
}

struct PostLoadParams {
    subdomain: kchat_api::Subdomain,
    channel_id: Uuid,
    request_id: u64,
    reset_scroll: bool,
}

fn spawn_load_posts(ctx: &RuntimeContext, params: PostLoadParams, known_users: &HashSet<Uuid>) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let known = known_users.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let action = match load_channel_posts(
            &api,
            &params.subdomain,
            params.channel_id,
            None,
            &known,
        )
        .await
        {
            Ok((posts, users)) => Action::ChannelPostsLoaded {
                channel_id: params.channel_id,
                request_id: params.request_id,
                posts,
                users,
                reset_scroll: params.reset_scroll,
            },
            Err(err) => load_error_to_action(
                err,
                env_display,
                Some(params.channel_id),
                Some(params.request_id),
            ),
        };
        let _ = tx.send(action).await;
    });
}

struct OlderPostsParams {
    subdomain: kchat_api::Subdomain,
    channel_id: Uuid,
    before: Uuid,
    request_id: u64,
}

fn spawn_load_older_posts(
    ctx: &RuntimeContext,
    params: OlderPostsParams,
    known_users: &HashSet<Uuid>,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let known = known_users.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let action = match load_channel_posts(
            &api,
            &params.subdomain,
            params.channel_id,
            Some(params.before),
            &known,
        )
        .await
        {
            Ok((posts, users)) => Action::OlderPostsLoaded {
                channel_id: params.channel_id,
                request_id: params.request_id,
                posts,
                users,
            },
            Err(err) if err.is_unauthorized => Action::AuthFailed {
                reason: err.message,
                env_path_display: env_display,
            },
            Err(err) => Action::OlderPostsFailed {
                channel_id: params.channel_id,
                request_id: params.request_id,
                message: err.message,
            },
        };
        let _ = tx.send(action).await;
    });
}

fn spawn_send_message(
    ctx: &RuntimeContext,
    subdomain: kchat_api::Subdomain,
    channel_id: Uuid,
    message: String,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let action = match send_post(&api, &subdomain, channel_id, message).await {
            Ok(post) => Action::PostSent(Box::new(post)),
            Err(err) => load_error_to_action(err, env_display, Some(channel_id), None),
        };
        let _ = tx.send(action).await;
    });
}

fn spawn_refresh_channels(
    ctx: &RuntimeContext,
    subdomain: kchat_api::Subdomain,
    team_id: Uuid,
    me_id: Option<Uuid>,
    known_users: &HashSet<Uuid>,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let Some(guard) = InFlightGuard::try_acquire(&ctx.channels_refresh_in_flight) else {
        return;
    };
    let tx = ctx.tx.clone();
    let known = known_users.clone();
    tokio::spawn(async move {
        let _active = guard;
        if let Ok(snapshot) = refresh_channels(&api, &subdomain, team_id, me_id, &known).await {
            let _ = tx.send(Action::ChannelsRefreshed(Box::new(snapshot))).await;
        }
    });
}

fn spawn_refresh_statuses(
    ctx: &RuntimeContext,
    subdomain: kchat_api::Subdomain,
    user_ids: Vec<Uuid>,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let Some(guard) = InFlightGuard::try_acquire(&ctx.statuses_refresh_in_flight) else {
        return;
    };
    let tx = ctx.tx.clone();
    tokio::spawn(async move {
        let _active = guard;
        if let Ok(statuses) = refresh_statuses(&api, &subdomain, &user_ids).await {
            let _ = tx.send(Action::StatusesRefreshed(statuses)).await;
        }
    });
}

fn spawn_mark_viewed(
    ctx: &RuntimeContext,
    subdomain: kchat_api::Subdomain,
    channel_id: Uuid,
    post_id: Uuid,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    tokio::spawn(async move {
        if mark_channel_viewed(&api, &subdomain, channel_id)
            .await
            .is_err()
        {
            let _ = tx
                .send(Action::MarkViewedFailed {
                    channel_id,
                    post_id,
                })
                .await;
        }
    });
}

fn handle_connect_effect(ctx: &mut RuntimeContext, token: BearerToken, save_token: bool) {
    let env_display = ctx.store.env_path().display().to_string();
    info!(
        save_token,
        "attempting kChat connection with user-provided token"
    );
    let Ok(client) = KchatClient::new(&token) else {
        warn!("failed to construct HTTP client for validated token");
        let tx = ctx.tx.clone();
        tokio::spawn(async move {
            let _ = tx
                .send(Action::AuthFailed {
                    reason: t!("error.invalid_token").into_owned(),
                    env_path_display: env_display,
                })
                .await;
        });
        return;
    };

    ctx.api = Some(client.clone());
    let store = ctx.store.clone();
    let cfg = ctx.user_config.clone();
    let tx = ctx.tx.clone();

    tokio::spawn(async move {
        match load_workspace(&client, cfg.workspace.as_deref()).await {
            Ok(snapshot) => {
                if save_token && let Err(err) = store.save_token(&token) {
                    warn!(error = %err, "failed to save token to config .env");
                }
                if let Err(err) = store.save_config(&cfg) {
                    warn!(error = %err, "failed to save config.toml");
                }
                let _ = tx.send(Action::WorkspaceLoaded(Box::new(snapshot))).await;
            }
            Err(err) => {
                let _ = tx
                    .send(Action::AuthFailed {
                        reason: err.message,
                        env_path_display: env_display,
                    })
                    .await;
            }
        }
    });
}
