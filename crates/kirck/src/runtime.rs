//! Async TEA runtime loop connecting terminal events, `kchat-api`, config store, and Ratatui.

use std::{collections::HashSet, io::stdout};

use color_eyre::Result;
use crossterm::{
    event::{DisableBracketedPaste, EnableBracketedPaste, Event, EventStream, KeyEventKind},
    execute,
};
use futures_util::StreamExt;
use kchat_api::{BearerToken, KchatClient};
use rust_i18n::t;
use tokio::sync::mpsc;
use tracing::{info, warn};
use uuid::Uuid;

use crate::{
    action::{Action, Effect, reduce},
    config::{ConfigStore, UserConfig},
    loader::{load_channel_posts, load_workspace},
    state::AppState,
    theme::Theme,
    ui,
};

const ACTION_CHANNEL_CAPACITY: usize = 64;

struct RuntimeContext {
    api: Option<KchatClient>,
    store: ConfigStore,
    user_config: UserConfig,
    tx: mpsc::Sender<Action>,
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
    };
    let mut events = EventStream::new();

    while !state.should_quit {
        terminal.draw(|frame| ui::draw(frame, &state))?;

        let action = tokio::select! {
            maybe_action = rx.recv() => maybe_action,
            maybe_event = events.next() => match maybe_event {
                Some(Ok(Event::Key(key))) if key.kind == KeyEventKind::Press => {
                    Some(Action::Key(key))
                }
                Some(Ok(Event::Paste(text))) => Some(Action::Paste(text)),
                Some(Err(_)) | None => {
                    state.should_quit = true;
                    None
                }
                _ => continue,
            },
        };

        if let Some(action) = action {
            let effects = reduce(&mut state, action);
            dispatch_effects(&mut ctx, &state, effects);
        }
    }

    info!("kirck TUI exited cleanly");
    Ok(())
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
        match effect {
            Effect::ConnectWithToken {
                raw_token,
                save_token,
            } => handle_connect_effect(ctx, &raw_token, save_token),
            Effect::LoadChannelPosts {
                subdomain,
                channel_id,
            } => {
                let Some(api) = ctx.api.clone() else {
                    continue;
                };
                let tx = ctx.tx.clone();
                let known = known_users.clone();
                tokio::spawn(async move {
                    let action =
                        match load_channel_posts(&api, &subdomain, channel_id, &known).await {
                            Ok((posts, users)) => Action::ChannelPostsLoaded {
                                channel_id,
                                posts,
                                users,
                            },
                            Err(err) => Action::ApiError(err),
                        };
                    let _ = tx.send(action).await;
                });
            }
        }
    }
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
