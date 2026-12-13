//! Asynchronous kChat thread API task spawners invoked by the TEA runtime.

use std::collections::HashSet;

use uuid::Uuid;

use super::{RuntimeContext, load_error_to_action_with, unauthorized_action};
use crate::{
    action::{
        Action, DraftClearPolicy, MarkThreadReadParams, PostAction, ReplyOrigin, SentPost,
        ThreadAction, ThreadLoadParams, ThreadReplyParams,
    },
    loader::{LoadError, load_post_thread, mark_thread_read, send_thread_reply},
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

pub(super) fn post_or_reply_sent_action(
    generation: u64,
    reply_origin: Option<ReplyOrigin>,
    post: kerm_chat_api::models::post::Post,
    draft_policy: DraftClearPolicy,
) -> Action {
    let sent = Box::new(SentPost { post, draft_policy });
    match reply_origin {
        Some(origin) => Action::Thread(ThreadAction::ReplySent { origin, sent }),
        None => Action::Post(PostAction::Sent { generation, sent }),
    }
}

pub(super) fn reply_error_action(
    err: LoadError,
    env_display: &str,
    generation: u64,
    channel_id: Uuid,
    root_post_id: Uuid,
) -> Action {
    unauthorized_action(&err, env_display, generation).unwrap_or(Action::Thread(
        ThreadAction::ReplyFailed {
            generation,
            channel_id,
            root_post_id,
            message: err.message,
        },
    ))
}

pub(super) fn spawn_send_thread_reply(ctx: &RuntimeContext, params: ThreadReplyParams) {
    let (generation, channel_id, root_post_id) =
        (params.generation, params.channel_id, params.root_post_id);
    let origin = ReplyOrigin {
        generation,
        subdomain: params.subdomain.clone(),
        sender_user_id: params.sender_user_id,
    };
    let draft_policy = params.draft_policy;
    ctx.spawn_api_result_or(
        move |api| async move {
            send_thread_reply(
                &api,
                &params.subdomain,
                channel_id,
                root_post_id,
                params.message,
            )
            .await
            .map(|post| SentPost { post, draft_policy })
        },
        move |sent| {
            Action::Thread(ThreadAction::ReplySent {
                origin,
                sent: Box::new(sent),
            })
        },
        move |err, env| reply_error_action(err, env, generation, channel_id, root_post_id),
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
