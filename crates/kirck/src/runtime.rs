//! Async TEA runtime loop connecting terminal events, `kchat-api`, `kchat-realtime`, and Ratatui.

use std::{collections::HashSet, io::stdout, time::Duration};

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
        load_channel_posts, load_workspace, mark_channel_viewed, refresh_channels,
        refresh_statuses, send_post,
    },
    state::AppState,
    theme::Theme,
    ui,
};

const ACTION_CHANNEL_CAPACITY: usize = 64;
const REALTIME_CHANNEL_CAPACITY: usize = 64;

struct RuntimeContext {
    api: Option<KchatClient>,
    store: ConfigStore,
    user_config: UserConfig,
    tx: mpsc::Sender<Action>,
    realtime_task: Option<JoinHandle<()>>,
    realtime_cmd_tx: Option<mpsc::Sender<RealtimeCommand>>,
}

impl Drop for RuntimeContext {
    fn drop(&mut self) {
        if let Some(handle) = self.realtime_task.take() {
            handle.abort();
        }
    }
}

/// Runs the interactive TUI event loop (starting on onboarding if no valid token is available).
pub(crate) async fn run(
    store: ConfigStore,
    user_config: UserConfig,
    initial_token: Option<String>,
) -> Result<()> {
    let mut terminal = ratatui::init();
    let _ = execute!(stdout(), EnableBracketedPaste);

    let result = run_loop(&mut terminal, store, user_config, initial_token).await;

    let _ = execute!(stdout(), DisableBracketedPaste);
    ratatui::restore();
    result
}

async fn run_loop(
    terminal: &mut ratatui::DefaultTerminal,
    store: ConfigStore,
    user_config: UserConfig,
    initial_token: Option<String>,
) -> Result<()> {
    let theme = Theme::from_preset(user_config.theme);
    let env_display = store.env_path().display().to_string();
    let (tx, mut rx) = mpsc::channel::<Action>(ACTION_CHANNEL_CAPACITY);

    let (mut state, api) = build_initial_state(
        theme,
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
        realtime_task: None,
        realtime_cmd_tx: None,
    };
    let mut events = EventStream::new();
    let mut tick = interval(Duration::from_secs(1));

    while !state.should_quit {
        terminal.draw(|frame| ui::draw(frame, &state))?;
        if let Some(action) = next_ui_action(&mut rx, &mut events, &mut tick, &mut state).await {
            let effects = reduce(&mut state, action);
            dispatch_effects(&mut ctx, &state, effects);
        }
    }

    info!("kirck TUI exited cleanly");
    Ok(())
}

async fn next_ui_action(
    rx: &mut mpsc::Receiver<Action>,
    events: &mut EventStream,
    tick: &mut tokio::time::Interval,
    state: &mut AppState,
) -> Option<Action> {
    tokio::select! {
        maybe_action = rx.recv() => maybe_action,
        _ = tick.tick(), if !state.typing_users.is_empty() => Some(Action::Tick),
        maybe_event = events.next() => map_terminal_event(maybe_event, state),
    }
}

fn map_terminal_event(
    maybe_event: Option<std::io::Result<Event>>,
    state: &mut AppState,
) -> Option<Action> {
    match maybe_event {
        Some(Ok(Event::Key(key))) if key.kind == KeyEventKind::Press => Some(Action::Key(key)),
        Some(Ok(Event::Paste(text))) => Some(Action::Paste(text)),
        Some(Err(_)) | None => {
            state.should_quit = true;
            None
        }
        _ => None,
    }
}

fn build_initial_state(
    theme: Theme,
    env_display: &str,
    initial_token: Option<&str>,
    preferred_workspace: Option<String>,
    tx: &mpsc::Sender<Action>,
) -> (AppState, Option<KchatClient>) {
    let Some(raw) = initial_token else {
        return (
            AppState::onboarding(theme, env_display.to_owned(), None),
            None,
        );
    };

    BearerToken::parse(raw)
        .and_then(|token| KchatClient::new(&token))
        .map_or_else(
            |_| {
                (
                    AppState::onboarding(
                        theme,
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
                (AppState::new(theme), Some(api))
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
            Err(reason) => Action::AuthFailed {
                reason,
                env_path_display,
            },
        };
        let _ = tx.send(action).await;
    });
}

fn dispatch_effects(ctx: &mut RuntimeContext, state: &AppState, effects: Vec<Effect>) {
    let known_users: HashSet<Uuid> = state.users.keys().copied().collect();
    for effect in effects {
        dispatch_one_effect(ctx, effect, &known_users);
    }
}

fn dispatch_one_effect(ctx: &mut RuntimeContext, effect: Effect, known_users: &HashSet<Uuid>) {
    match effect {
        Effect::ConnectWithToken {
            raw_token,
            save_token,
        } => handle_connect_effect(ctx, &raw_token, save_token),
        Effect::StartRealtime(sub) => start_realtime_session(ctx, sub),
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
        Effect::LoadChannelPosts {
            subdomain,
            channel_id,
            reset_scroll,
        } => spawn_load_posts(ctx, subdomain, channel_id, reset_scroll, known_users),
        Effect::SendMessage {
            subdomain,
            channel_id,
            message,
        } => spawn_send_message(ctx, subdomain, channel_id, message),
        Effect::RefreshChannels { subdomain, team_id } => {
            spawn_refresh_channels(ctx, subdomain, team_id);
        }
        Effect::RefreshStatuses {
            subdomain,
            user_ids,
        } => spawn_refresh_statuses(ctx, subdomain, user_ids),
        Effect::MarkChannelViewed {
            subdomain,
            channel_id,
        } => spawn_mark_viewed(ctx, subdomain, channel_id),
    }
}

fn start_realtime_session(ctx: &mut RuntimeContext, sub: WorkspaceSubscription) {
    if let Some(handle) = ctx.realtime_task.take() {
        handle.abort();
    }
    let Some(api) = ctx.api.clone() else {
        return;
    };

    let tx_actions = ctx.tx.clone();
    let (cmd_tx, mut cmd_rx) = mpsc::channel(REALTIME_CHANNEL_CAPACITY);
    ctx.realtime_cmd_tx = Some(cmd_tx);

    let config = PusherConfig::new(vec![sub]);
    ctx.realtime_task = Some(tokio::spawn(async move {
        let (rt_tx, mut rt_rx) = mpsc::channel(REALTIME_CHANNEL_CAPACITY);
        let session_task = tokio::spawn(async move {
            run_session(&api, &config, &rt_tx, &mut cmd_rx).await;
        });

        while let Some(event) = rt_rx.recv().await {
            if tx_actions.send(Action::Realtime(event)).await.is_err() {
                break;
            }
        }
        session_task.abort();
    }));
}

fn send_realtime_cmd(ctx: &RuntimeContext, cmd: RealtimeCommand) {
    if let Some(cmd_tx) = &ctx.realtime_cmd_tx {
        let _ = cmd_tx.try_send(cmd);
    }
}

fn spawn_load_posts(
    ctx: &RuntimeContext,
    subdomain: kchat_api::Subdomain,
    channel_id: Uuid,
    reset_scroll: bool,
    known_users: &HashSet<Uuid>,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let known = known_users.clone();
    tokio::spawn(async move {
        let action = match load_channel_posts(&api, &subdomain, channel_id, &known).await {
            Ok((posts, users)) => Action::ChannelPostsLoaded {
                channel_id,
                posts,
                users,
                reset_scroll,
            },
            Err(err) => Action::ApiError(err),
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
    tokio::spawn(async move {
        let action = match send_post(&api, &subdomain, channel_id, message).await {
            Ok(post) => Action::PostSent(Box::new(post)),
            Err(err) => Action::ApiError(err),
        };
        let _ = tx.send(action).await;
    });
}

fn spawn_refresh_channels(ctx: &RuntimeContext, subdomain: kchat_api::Subdomain, team_id: Uuid) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    tokio::spawn(async move {
        if let Ok((channels, members)) = refresh_channels(&api, &subdomain, team_id).await {
            let _ = tx
                .send(Action::ChannelsRefreshed { channels, members })
                .await;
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
    let tx = ctx.tx.clone();
    tokio::spawn(async move {
        if let Ok(statuses) = refresh_statuses(&api, &subdomain, &user_ids).await {
            let _ = tx.send(Action::StatusesRefreshed(statuses)).await;
        }
    });
}

fn spawn_mark_viewed(ctx: &RuntimeContext, subdomain: kchat_api::Subdomain, channel_id: Uuid) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    tokio::spawn(async move {
        let _ = mark_channel_viewed(&api, &subdomain, channel_id).await;
    });
}

fn handle_connect_effect(ctx: &mut RuntimeContext, raw_token: &str, save_token: bool) {
    let env_display = ctx.store.env_path().display().to_string();
    info!(
        save_token,
        "attempting kChat connection with user-provided token"
    );
    let Ok(client) = BearerToken::parse(raw_token).and_then(|token| KchatClient::new(&token))
    else {
        warn!("onboarding token failed local format validation");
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
    let raw_owned = raw_token.to_owned();
    let tx = ctx.tx.clone();

    tokio::spawn(async move {
        match load_workspace(&client, cfg.workspace.as_deref()).await {
            Ok(snapshot) => {
                if save_token && let Err(err) = store.save_token(&raw_owned) {
                    warn!(error = %err, "failed to save token to config .env");
                }
                if let Err(err) = store.save_config(&cfg) {
                    warn!(error = %err, "failed to save config.toml");
                }
                let _ = tx.send(Action::WorkspaceLoaded(Box::new(snapshot))).await;
            }
            Err(reason) => {
                let _ = tx
                    .send(Action::AuthFailed {
                        reason,
                        env_path_display: env_display,
                    })
                    .await;
            }
        }
    });
}
