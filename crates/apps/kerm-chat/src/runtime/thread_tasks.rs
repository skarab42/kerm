//! Asynchronous kChat thread API task spawners invoked by the TEA runtime.

use std::collections::HashSet;

use kerm_chat_api::Subdomain;
use tracing::warn;
use uuid::Uuid;

use super::{RuntimeContext, load_error_to_action, send_action};
use crate::{
    action::Action,
    loader::{load_post_thread, mark_thread_read, send_thread_reply},
    state::LoadedThreadPage,
};

pub(super) struct ThreadLoadParams {
    pub(super) generation: u64,
    pub(super) subdomain: Subdomain,
    pub(super) channel_id: Uuid,
    pub(super) root_post_id: Uuid,
    pub(super) from_post: Option<Uuid>,
    pub(super) request_id: u64,
}

pub(super) struct ThreadReplyParams {
    pub(super) generation: u64,
    pub(super) subdomain: Subdomain,
    pub(super) channel_id: Uuid,
    pub(super) root_post_id: Uuid,
    pub(super) message: String,
}

pub(super) fn spawn_load_thread(
    ctx: &RuntimeContext,
    params: ThreadLoadParams,
    known_users: &HashSet<Uuid>,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let known = known_users.clone();
    let env_display = ctx.store.env_path().display().to_string();
    let is_older_page = params.from_post.is_some();
    tokio::spawn(async move {
        let action = match load_post_thread(
            &api,
            &params.subdomain,
            params.root_post_id,
            params.from_post,
            &known,
        )
        .await
        {
            Ok((posts, users)) => Action::ThreadLoaded(Box::new(LoadedThreadPage {
                channel_id: params.channel_id,
                root_post_id: params.root_post_id,
                request_id: params.request_id,
                is_older_page,
                posts,
                users,
            })),
            Err(err) if err.is_unauthorized => Action::AuthFailed {
                generation: params.generation,
                reason: err.message,
                env_path_display: env_display,
            },
            Err(err) => Action::ThreadLoadFailed {
                generation: params.generation,
                channel_id: params.channel_id,
                root_post_id: params.root_post_id,
                request_id: params.request_id,
                is_older_page,
                message: err.message,
            },
        };
        send_action(&tx, action).await;
    });
}

pub(super) fn spawn_send_thread_reply(ctx: &RuntimeContext, params: ThreadReplyParams) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let action = match send_thread_reply(
            &api,
            &params.subdomain,
            params.channel_id,
            params.root_post_id,
            params.message,
        )
        .await
        {
            Ok(post) => Action::ThreadReplySent {
                generation: params.generation,
                post: Box::new(post),
            },
            Err(err) => load_error_to_action(
                err,
                env_display,
                params.generation,
                Some(params.channel_id),
                None,
            ),
        };
        send_action(&tx, action).await;
    });
}

pub(super) fn spawn_mark_thread_read(
    ctx: &RuntimeContext,
    subdomain: Subdomain,
    team_id: Uuid,
    thread_id: Uuid,
    timestamp_ms: u64,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    tokio::spawn(async move {
        if let Err(err) = mark_thread_read(&api, &subdomain, team_id, thread_id, timestamp_ms).await
        {
            warn!(%thread_id, error = %err.message, "failed to mark thread read");
        }
    });
}
