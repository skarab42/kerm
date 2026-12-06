//! Asynchronous kChat HTTP API task spawners invoked by the TEA runtime.

use std::collections::HashSet;

use kchat_api::{BearerToken, KchatClient, Subdomain};
use rust_i18n::t;
use tracing::{info, warn};
use uuid::Uuid;

use super::{InFlightGuard, RuntimeContext, load_error_to_action};
use crate::{
    action::Action,
    loader::{
        load_channel_posts, load_workspace, mark_channel_viewed, refresh_channels,
        refresh_statuses, send_post,
    },
};

pub(super) struct PostLoadParams {
    pub(super) subdomain: Subdomain,
    pub(super) channel_id: Uuid,
    pub(super) request_id: u64,
    pub(super) reset_scroll: bool,
}

pub(super) struct OlderPostsParams {
    pub(super) subdomain: Subdomain,
    pub(super) channel_id: Uuid,
    pub(super) before: Uuid,
    pub(super) request_id: u64,
}

pub(super) fn spawn_load_posts(
    ctx: &RuntimeContext,
    params: PostLoadParams,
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

pub(super) fn spawn_load_older_posts(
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

pub(super) fn spawn_send_message(
    ctx: &RuntimeContext,
    subdomain: Subdomain,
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

pub(super) fn spawn_refresh_channels(
    ctx: &RuntimeContext,
    subdomain: Subdomain,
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

pub(super) fn spawn_refresh_statuses(
    ctx: &RuntimeContext,
    subdomain: Subdomain,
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

pub(super) fn spawn_mark_viewed(
    ctx: &RuntimeContext,
    subdomain: Subdomain,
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

pub(super) fn handle_connect_effect(
    ctx: &mut RuntimeContext,
    token: BearerToken,
    save_token: bool,
) {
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
