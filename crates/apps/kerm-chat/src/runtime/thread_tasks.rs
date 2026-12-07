//! Asynchronous kChat thread API task spawners invoked by the TEA runtime.

use std::collections::HashSet;

use kerm_chat_api::Subdomain;
use tracing::warn;
use uuid::Uuid;

use super::{RuntimeContext, load_error_to_action};
use crate::{
    action::{Action, Effect},
    loader::{load_post_thread, mark_thread_read, send_thread_reply},
    state::LoadedThreadPage,
};

pub(super) fn dispatch_thread_effect(
    ctx: &RuntimeContext,
    effect: Effect,
    known_users: &HashSet<Uuid>,
) {
    match effect {
        Effect::LoadPostThread {
            generation,
            subdomain,
            channel_id,
            root_post_id,
            from_post,
            request_id,
        } => spawn_load_thread(
            ctx,
            ThreadLoadParams {
                generation,
                subdomain,
                channel_id,
                root_post_id,
                from_post,
                request_id,
            },
            known_users,
        ),
        Effect::SendThreadReply {
            generation,
            subdomain,
            channel_id,
            root_post_id,
            message,
        } => spawn_send_thread_reply(
            ctx,
            ThreadReplyParams {
                generation,
                subdomain,
                channel_id,
                root_post_id,
                message,
            },
        ),
        Effect::MarkThreadRead {
            subdomain,
            team_id,
            thread_id,
            timestamp_ms,
        } => spawn_mark_thread_read(ctx, subdomain, team_id, thread_id, timestamp_ms),
        _ => {}
    }
}

struct ThreadLoadParams {
    generation: u64,
    subdomain: Subdomain,
    channel_id: Uuid,
    root_post_id: Uuid,
    from_post: Option<Uuid>,
    request_id: u64,
}

struct ThreadReplyParams {
    generation: u64,
    subdomain: Subdomain,
    channel_id: Uuid,
    root_post_id: Uuid,
    message: String,
}

fn spawn_load_thread(ctx: &RuntimeContext, params: ThreadLoadParams, known_users: &HashSet<Uuid>) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let known = known_users.clone();
    let env_display = ctx.store.env_path().display().to_string();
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
                is_older_page: params.from_post.is_some(),
                posts,
                users,
            })),
            Err(err) => load_error_to_action(
                err,
                env_display,
                params.generation,
                Some(params.channel_id),
                None,
            ),
        };
        let _ = tx.send(action).await;
    });
}

fn spawn_send_thread_reply(ctx: &RuntimeContext, params: ThreadReplyParams) {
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
            Ok(post) => Action::ThreadReplySent(Box::new(post)),
            Err(err) => load_error_to_action(
                err,
                env_display,
                params.generation,
                Some(params.channel_id),
                None,
            ),
        };
        let _ = tx.send(action).await;
    });
}

fn spawn_mark_thread_read(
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
