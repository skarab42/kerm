//! TEA effect dispatcher and Pusher real-time session lifecycle helpers.

use std::collections::HashSet;

use kchat_api::Subdomain;
use kchat_realtime::{PusherConfig, RealtimeCommand, WorkspaceSubscription, run_session};
use tokio::sync::mpsc;
use tracing::warn;
use uuid::Uuid;

use super::{
    REALTIME_CHANNEL_CAPACITY, RealtimeHandle, RuntimeContext,
    api_tasks::{
        OlderPostsParams, PostLoadParams, handle_connect_effect, spawn_load_older_posts,
        spawn_load_posts, spawn_mark_viewed, spawn_refresh_channels, spawn_refresh_statuses,
        spawn_send_message,
    },
    spawn_workspace_load,
};
use crate::{
    action::{Action, Effect},
    state::AppState,
    theme::ThemePreset,
};

pub(super) fn dispatch_effects(ctx: &mut RuntimeContext, state: &AppState, effects: Vec<Effect>) {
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

fn handle_switch_workspace(ctx: &mut RuntimeContext, subdomain: &Subdomain) {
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
