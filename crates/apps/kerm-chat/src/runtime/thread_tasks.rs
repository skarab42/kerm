//! Asynchronous kChat thread API task spawners invoked by the TEA runtime.

use std::collections::HashSet;

use uuid::Uuid;

use super::{RuntimeContext, load_error_to_action_with};
use crate::{
    action::{Action, MarkThreadReadParams, ThreadAction, ThreadLoadParams, ThreadReplyParams},
    loader::{load_post_thread, mark_thread_read, send_thread_reply},
    state::LoadedThreadPage,
};

pub(super) fn spawn_load_thread(
    ctx: &RuntimeContext,
    params: ThreadLoadParams,
    known_users: &HashSet<Uuid>,
) {
    let known = known_users.clone();
    let is_older_page = params.from_post.is_some();
    ctx.spawn_api_action(move |api, env_display| async move {
        let action = match load_post_thread(
            &api,
            &params.subdomain,
            params.root_post_id,
            params.from_post,
            &known,
        )
        .await
        {
            Ok((posts, users)) => {
                Action::Thread(ThreadAction::Loaded(Box::new(LoadedThreadPage {
                    channel_id: params.channel_id,
                    root_post_id: params.root_post_id,
                    request_id: params.request_id,
                    is_older_page,
                    posts,
                    users,
                })))
            }
            Err(err) => {
                load_error_to_action_with(err, &env_display, params.generation, |message| {
                    Action::Thread(ThreadAction::LoadFailed {
                        generation: params.generation,
                        channel_id: params.channel_id,
                        root_post_id: params.root_post_id,
                        request_id: params.request_id,
                        is_older_page,
                        message,
                    })
                })
            }
        };
        Some(action)
    });
}

pub(super) fn spawn_send_thread_reply(ctx: &RuntimeContext, params: ThreadReplyParams) {
    let generation = params.generation;
    ctx.spawn_api_result(
        generation,
        Some(params.channel_id),
        move |api| async move {
            send_thread_reply(
                &api,
                &params.subdomain,
                params.channel_id,
                params.root_post_id,
                params.message,
            )
            .await
        },
        move |post| {
            Action::Thread(ThreadAction::ReplySent {
                generation,
                post: Box::new(post),
            })
        },
    );
}

pub(super) fn spawn_mark_thread_read(ctx: &RuntimeContext, params: MarkThreadReadParams) {
    ctx.spawn_api_unit_with_auth_check(
        params.generation,
        "failed to mark thread read",
        move |api| async move {
            mark_thread_read(
                &api,
                &params.subdomain,
                params.team_id,
                params.thread_id,
                params.timestamp_ms,
            )
            .await
        },
    );
}
