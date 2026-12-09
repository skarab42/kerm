//! Asynchronous kChat HTTP API task spawners invoked by the TEA runtime.

use std::collections::HashSet;

use kerm_chat_api::{ChatClient, Subdomain};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::{RuntimeContext, load_error_to_action, send_action};
use crate::{
    action::Action,
    loader::{
        load_channel_posts, mark_channel_viewed, refresh_channels, refresh_statuses, send_post,
    },
};

pub(super) struct PostLoadParams {
    pub(super) generation: u64,
    pub(super) subdomain: Subdomain,
    pub(super) channel_id: Uuid,
    pub(super) request_id: u64,
    pub(super) reset_scroll: bool,
}

pub(super) struct OlderPostsParams {
    pub(super) generation: u64,
    pub(super) subdomain: Subdomain,
    pub(super) channel_id: Uuid,
    pub(super) before: Uuid,
    pub(super) request_id: u64,
}

pub(super) struct RefreshChannelsParams {
    pub(super) generation: u64,
    pub(super) subdomain: Subdomain,
    pub(super) team_id: Uuid,
    pub(super) me_id: Option<Uuid>,
}

pub(super) struct RefreshChannelsJob {
    pub(super) params: RefreshChannelsParams,
    pub(super) known_users: HashSet<Uuid>,
}

pub(super) struct RefreshStatusesParams {
    pub(super) generation: u64,
    pub(super) subdomain: Subdomain,
    pub(super) user_ids: Vec<Uuid>,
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

    if params.reset_scroll {
        ctx.posts_refresh.clear_pending();
        tokio::spawn(async move {
            let action = fetch_channel_posts_action(&api, params, &known, env_display).await;
            send_action(&tx, action).await;
        });
        return;
    }

    let coalescer = ctx.posts_refresh.clone();
    let Some(first) = coalescer.try_start_or_queue(params) else {
        return;
    };
    tokio::spawn(async move {
        let mut current = Some(first);
        while let Some(next_params) = current {
            let action =
                fetch_channel_posts_action(&api, next_params, &known, env_display.clone()).await;
            send_action(&tx, action).await;
            current = coalescer.take_pending_or_finish();
        }
    });
}

async fn fetch_channel_posts_action(
    api: &ChatClient,
    params: PostLoadParams,
    known_users: &HashSet<Uuid>,
    env_display: String,
) -> Action {
    match load_channel_posts(api, &params.subdomain, params.channel_id, None, known_users).await {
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
            params.generation,
            Some(params.channel_id),
            Some(params.request_id),
        ),
    }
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
                generation: params.generation,
                reason: err.message,
                env_path_display: env_display,
            },
            Err(err) => Action::OlderPostsFailed {
                channel_id: params.channel_id,
                request_id: params.request_id,
                message: err.message,
            },
        };
        send_action(&tx, action).await;
    });
}

pub(super) fn spawn_send_message(
    ctx: &RuntimeContext,
    generation: u64,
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
            Err(err) => load_error_to_action(err, env_display, generation, Some(channel_id), None),
        };
        send_action(&tx, action).await;
    });
}

pub(super) fn spawn_refresh_channels(
    ctx: &RuntimeContext,
    params: RefreshChannelsParams,
    known_users: &HashSet<Uuid>,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let coalescer = ctx.channels_refresh.clone();
    let Some(first) = coalescer.try_start_or_queue(RefreshChannelsJob {
        params,
        known_users: known_users.clone(),
    }) else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let mut current = Some(first);
        while let Some(job) = current {
            if run_refresh_channels_once(&api, &tx, job, &env_display).await {
                coalescer.clear_pending();
            }
            current = coalescer.take_pending_or_finish();
        }
    });
}

async fn run_refresh_channels_once(
    api: &ChatClient,
    tx: &mpsc::Sender<Action>,
    job: RefreshChannelsJob,
    env_display: &str,
) -> bool {
    let RefreshChannelsJob {
        params,
        known_users,
    } = job;
    match refresh_channels(
        api,
        &params.subdomain,
        params.team_id,
        params.me_id,
        &known_users,
    )
    .await
    {
        Ok(snapshot) => {
            send_action(
                tx,
                Action::ChannelsRefreshed {
                    generation: params.generation,
                    snapshot: Box::new(snapshot),
                },
            )
            .await;
            false
        }
        Err(err) if err.is_unauthorized => {
            send_action(
                tx,
                Action::AuthFailed {
                    generation: params.generation,
                    reason: err.message,
                    env_path_display: env_display.to_owned(),
                },
            )
            .await;
            true
        }
        Err(_) => false,
    }
}

pub(super) fn spawn_refresh_statuses(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    user_ids: Vec<Uuid>,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let coalescer = ctx.statuses_refresh.clone();
    let Some(first) = coalescer.try_start_or_queue(RefreshStatusesParams {
        generation,
        subdomain,
        user_ids,
    }) else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let mut current = Some(first);
        while let Some(params) = current {
            if run_refresh_statuses_once(&api, &tx, params, &env_display).await {
                coalescer.clear_pending();
            }
            current = coalescer.take_pending_or_finish();
        }
    });
}

async fn run_refresh_statuses_once(
    api: &ChatClient,
    tx: &mpsc::Sender<Action>,
    params: RefreshStatusesParams,
    env_display: &str,
) -> bool {
    match refresh_statuses(api, &params.subdomain, &params.user_ids).await {
        Ok(statuses) => {
            send_action(
                tx,
                Action::StatusesRefreshed {
                    generation: params.generation,
                    statuses,
                },
            )
            .await;
            false
        }
        Err(err) if err.is_unauthorized => {
            send_action(
                tx,
                Action::AuthFailed {
                    generation: params.generation,
                    reason: err.message,
                    env_path_display: env_display.to_owned(),
                },
            )
            .await;
            true
        }
        Err(_) => false,
    }
}

pub(super) fn spawn_mark_viewed(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    channel_id: Uuid,
    post_id: Uuid,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        if let Err(err) = mark_channel_viewed(&api, &subdomain, channel_id).await {
            send_action(
                &tx,
                Action::MarkViewedFailed {
                    channel_id,
                    post_id,
                },
            )
            .await;
            if err.is_unauthorized {
                send_action(
                    &tx,
                    Action::AuthFailed {
                        generation,
                        reason: err.message,
                        env_path_display: env_display,
                    },
                )
                .await;
            }
        }
    });
}
