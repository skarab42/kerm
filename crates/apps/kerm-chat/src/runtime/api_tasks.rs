//! Asynchronous kChat HTTP API task spawners invoked by the TEA runtime.

use std::collections::HashSet;

use kerm_chat_api::{BearerToken, ChatClient, Subdomain};
use rust_i18n::t;
use tracing::{info, warn};
use uuid::Uuid;

use super::{InFlightGuard, RuntimeContext, load_error_to_action};
use crate::{
    action::Action,
    attachments::{
        open_target_in_os, read_clipboard_image, save_bytes_to_downloads, save_bytes_to_temp_open,
    },
    loader::{
        SendAttachmentsParams, load_channel_posts, load_workspace, mark_channel_viewed,
        refresh_channels, refresh_statuses, send_post, send_post_with_attachments,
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
            let _ = tx.send(action).await;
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
            let _ = tx.send(action).await;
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
        let _ = tx.send(action).await;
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
        let _ = tx.send(action).await;
    });
}

pub(super) fn spawn_send_message_with_attachments(
    ctx: &RuntimeContext,
    params: SendAttachmentsParams,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    let generation = params.generation;
    let channel_id = params.channel_id;
    let is_thread = params.root_post_id.is_some();
    tokio::spawn(async move {
        let action = match send_post_with_attachments(&api, params).await {
            Ok(post) if is_thread => Action::ThreadReplySent {
                generation,
                post: Box::new(post),
            },
            Ok(post) => Action::PostSent(Box::new(post)),
            Err(err) => load_error_to_action(err, env_display, generation, Some(channel_id), None),
        };
        let _ = tx.send(action).await;
    });
}

pub(super) fn spawn_read_clipboard_image(ctx: &RuntimeContext, in_thread: bool) {
    let tx = ctx.tx.clone();
    tokio::spawn(async move {
        let result = tokio::task::spawn_blocking(read_clipboard_image)
            .await
            .unwrap_or_else(|_| Err(t!("attach.clipboard_unavailable").into_owned()));
        let _ = tx
            .send(Action::ClipboardImageRead { in_thread, result })
            .await;
    });
}

pub(super) struct DownloadAttachmentParams {
    pub(super) generation: u64,
    pub(super) subdomain: Subdomain,
    pub(super) file_id: String,
    pub(super) filename: String,
    pub(super) open_after: bool,
}

pub(super) fn spawn_download_attachment(ctx: &RuntimeContext, params: DownloadAttachmentParams) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let action =
            match crate::loader::download_file(&api, &params.subdomain, &params.file_id).await {
                Ok(bytes) => {
                    finish_attachment_transfer(params.filename, bytes, params.open_after).await
                }
                Err(load_err) => {
                    load_error_to_action(load_err, env_display, params.generation, None, None)
                }
            };
        let _ = tx.send(action).await;
    });
}

async fn finish_attachment_transfer(filename: String, bytes: Vec<u8>, open_after: bool) -> Action {
    let name_for_err = filename.clone();
    let res = tokio::task::spawn_blocking(move || {
        if open_after {
            let path = save_bytes_to_temp_open(&filename, &bytes)?;
            open_target_in_os(&path.to_string_lossy())?;
            Ok(t!("media.opened", name = filename.as_str()).into_owned())
        } else {
            let path = save_bytes_to_downloads(&filename, &bytes)?;
            Ok(t!("media.saved", path = path.display().to_string()).into_owned())
        }
    })
    .await
    .unwrap_or_else(|_| Err(t!("media.open_failed", name = name_for_err.as_str()).into_owned()));

    match res {
        Ok(message) => Action::MediaNotice {
            is_error: false,
            message,
        },
        Err(message) => Action::MediaNotice {
            is_error: true,
            message,
        },
    }
}

pub(super) fn spawn_open_url(ctx: &RuntimeContext, url: String) {
    let tx = ctx.tx.clone();
    tokio::spawn(async move {
        let name = url.clone();
        let res = tokio::task::spawn_blocking(move || open_target_in_os(&url))
            .await
            .unwrap_or_else(|_| Err(t!("media.open_failed", name = name.as_str()).into_owned()));
        let action = match res {
            Ok(()) => Action::MediaNotice {
                is_error: false,
                message: t!("media.opened", name = name.as_str()).into_owned(),
            },
            Err(message) => Action::MediaNotice {
                is_error: true,
                message,
            },
        };
        let _ = tx.send(action).await;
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
    let Some(guard) = InFlightGuard::try_acquire(&ctx.channels_refresh_in_flight) else {
        return;
    };
    let tx = ctx.tx.clone();
    let known = known_users.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let _active = guard;
        match refresh_channels(
            &api,
            &params.subdomain,
            params.team_id,
            params.me_id,
            &known,
        )
        .await
        {
            Ok(snapshot) => {
                let _ = tx
                    .send(Action::ChannelsRefreshed {
                        generation: params.generation,
                        snapshot: Box::new(snapshot),
                    })
                    .await;
            }
            Err(err) if err.is_unauthorized => {
                let _ = tx
                    .send(Action::AuthFailed {
                        generation: params.generation,
                        reason: err.message,
                        env_path_display: env_display,
                    })
                    .await;
            }
            Err(_) => {}
        }
    });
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
    let Some(guard) = InFlightGuard::try_acquire(&ctx.statuses_refresh_in_flight) else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let _active = guard;
        match refresh_statuses(&api, &subdomain, &user_ids).await {
            Ok(statuses) => {
                let _ = tx
                    .send(Action::StatusesRefreshed {
                        generation,
                        statuses,
                    })
                    .await;
            }
            Err(err) if err.is_unauthorized => {
                let _ = tx
                    .send(Action::AuthFailed {
                        generation,
                        reason: err.message,
                        env_path_display: env_display,
                    })
                    .await;
            }
            Err(_) => {}
        }
    });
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
            let _ = tx
                .send(Action::MarkViewedFailed {
                    channel_id,
                    post_id,
                })
                .await;
            if err.is_unauthorized {
                let _ = tx
                    .send(Action::AuthFailed {
                        generation,
                        reason: err.message,
                        env_path_display: env_display,
                    })
                    .await;
            }
        }
    });
}

pub(super) fn handle_connect_effect(
    ctx: &mut RuntimeContext,
    token: BearerToken,
    save_token: bool,
    generation: u64,
) {
    let env_display = ctx.store.env_path().display().to_string();
    info!(
        save_token,
        "attempting kChat connection with user-provided token"
    );
    let Ok(client) = ChatClient::new(&token) else {
        warn!("failed to construct HTTP client for validated token");
        let tx = ctx.tx.clone();
        tokio::spawn(async move {
            let _ = tx
                .send(Action::AuthFailed {
                    generation,
                    reason: t!("error.invalid_token").into_owned(),
                    env_path_display: env_display,
                })
                .await;
        });
        return;
    };

    ctx.reset_in_flight_guards();
    ctx.api = Some(client.clone());
    let store = ctx.store.clone();
    let cfg = ctx.user_config.clone();
    let tx = ctx.tx.clone();

    tokio::spawn(async move {
        let action = match load_workspace(&client, cfg.workspace.as_deref()).await {
            Ok(snapshot) => {
                persist_connected_config(&store, &cfg, &token, save_token);
                Action::WorkspaceLoaded {
                    generation,
                    snapshot: Box::new(snapshot),
                }
            }
            Err(err) => Action::AuthFailed {
                generation,
                reason: err.message,
                env_path_display: env_display,
            },
        };
        let _ = tx.send(action).await;
    });
}

fn persist_connected_config(
    store: &crate::config::ConfigStore,
    cfg: &crate::config::UserConfig,
    token: &BearerToken,
    save_token: bool,
) {
    if save_token && let Err(err) = store.save_token(token) {
        warn!(error = %err, "failed to save token to config .env");
    }
    if let Err(err) = store.save_config(cfg) {
        warn!(error = %err, "failed to save config.toml");
    }
}
