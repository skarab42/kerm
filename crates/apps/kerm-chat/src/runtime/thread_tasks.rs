//! Asynchronous kChat thread API task spawners invoked by the TEA runtime.

use std::{collections::HashSet, sync::Arc};

use kerm_chat_api::{ChatClient, ThreadListQuery};
use kerm_chat_core::loader::{
    LoadError, ThreadMutation, apply_thread_mutation, load_post_thread, load_threads_list,
    send_thread_reply,
};
use uuid::Uuid;

use super::{
    RuntimeContext, context::CoalesceMode, load_error_to_action_with, unauthorized_action,
};
use crate::{
    action::{
        Action, DraftClearPolicy, PostAction, PostEffect, QueryEffect, ReplyOrigin, SentPost,
        ThreadAction,
        params::{ThreadLoadParams, ThreadReplyParams, ThreadsListLoadParams},
    },
    i18n::format_load_error,
    state::{LoadedThreadPage, THREADS_PAGE_SIZE},
};

pub(super) fn spawn_thread_query(ctx: &RuntimeContext, effect: QueryEffect, known: &HashSet<Uuid>) {
    match effect {
        QueryEffect::LoadPostThread(params) => {
            let mode = CoalesceMode::for_paged(params.coalesce, params.from_post.is_some());
            ctx.spawn_fetch(&ctx.thread_refresh, mode, (params, known), fetch_thread);
        }
        QueryEffect::LoadThreadsList(params) => {
            let mode = CoalesceMode::for_paged(params.coalesce, params.before.is_some());
            ctx.spawn_fetch(&ctx.threads_list_refresh, mode, (params, known), fetch_list);
        }
        _ => {}
    }
}

async fn fetch_thread(
    api: ChatClient,
    params: ThreadLoadParams,
    known_users: Arc<HashSet<Uuid>>,
    env_display: String,
) -> Action {
    let is_older_page = params.from_post.is_some();
    match load_post_thread(
        &api,
        &params.subdomain,
        params.root_post_id,
        params.from_post,
        &known_users,
    )
    .await
    {
        Ok((posts, users)) => Action::Thread(ThreadAction::Loaded(Box::new(LoadedThreadPage {
            channel_id: params.channel_id,
            root_post_id: params.root_post_id,
            request_id: params.request_id,
            is_older_page,
            posts,
            users,
        }))),
        Err(err) => load_error_to_action_with(&err, &env_display, params.generation, |message| {
            Action::Thread(ThreadAction::LoadFailed {
                generation: params.generation,
                channel_id: params.channel_id,
                root_post_id: params.root_post_id,
                request_id: params.request_id,
                is_older_page,
                message,
            })
        }),
    }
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
    err: &LoadError,
    env_display: &str,
    generation: u64,
    channel_id: Uuid,
    root_post_id: Uuid,
) -> Action {
    unauthorized_action(err, env_display, generation).unwrap_or(Action::Thread(
        ThreadAction::ReplyFailed {
            generation,
            channel_id,
            root_post_id,
            message: format_load_error(err),
        },
    ))
}

struct ThreadMutationTask {
    generation: u64,
    subdomain: kerm_chat_api::Subdomain,
    team_id: Uuid,
    label: &'static str,
    surface_errors: bool,
    mutation: ThreadMutation,
}

pub(super) fn spawn_thread_post_effect(ctx: &RuntimeContext, effect: PostEffect) {
    if let PostEffect::SendThreadReply(params) = effect {
        spawn_send_thread_reply(ctx, params);
        return;
    }
    let Some(task) = thread_mutation_from_effect(effect) else {
        return;
    };
    if !task.surface_errors {
        ctx.spawn_api_unit_with_auth_check(task.generation, task.label, move |api| async move {
            apply_thread_mutation(&api, &task.subdomain, task.team_id, task.mutation).await
        });
        return;
    }
    let generation = task.generation;
    ctx.spawn_api_action(move |api, env_display| async move {
        let Err(err) =
            apply_thread_mutation(&api, &task.subdomain, task.team_id, task.mutation).await
        else {
            return None;
        };
        Some(
            unauthorized_action(&err, &env_display, generation).unwrap_or(Action::Thread(
                ThreadAction::MutationFailed {
                    generation,
                    message: format_load_error(&err),
                },
            )),
        )
    });
}

fn thread_mutation_from_effect(effect: PostEffect) -> Option<ThreadMutationTask> {
    match effect {
        PostEffect::MarkThreadRead(p) => Some(ThreadMutationTask {
            generation: p.generation,
            subdomain: p.subdomain,
            team_id: p.team_id,
            label: "failed to mark thread read",
            surface_errors: p.surface_errors,
            mutation: ThreadMutation::MarkRead {
                thread_id: p.thread_id,
                timestamp_ms: p.timestamp_ms,
            },
        }),
        PostEffect::MarkAllThreadsRead {
            generation,
            subdomain,
            team_id,
        } => Some(ThreadMutationTask {
            generation,
            subdomain,
            team_id,
            label: "failed to mark all threads read",
            surface_errors: true,
            mutation: ThreadMutation::MarkAllRead,
        }),
        PostEffect::MarkThreadUnread(p) => Some(ThreadMutationTask {
            generation: p.generation,
            subdomain: p.subdomain,
            team_id: p.team_id,
            label: "failed to mark thread unread",
            surface_errors: true,
            mutation: ThreadMutation::MarkUnread {
                thread_id: p.thread_id,
                post_id: p.post_id,
            },
        }),
        PostEffect::SetThreadFollowing(p) => Some(ThreadMutationTask {
            generation: p.generation,
            subdomain: p.subdomain,
            team_id: p.team_id,
            label: "failed to update thread following state",
            surface_errors: true,
            mutation: ThreadMutation::SetFollowing {
                thread_id: p.thread_id,
                following: p.following,
            },
        }),
        _ => None,
    }
}

#[cfg(test)]
pub(super) fn spawn_mark_thread_read(
    ctx: &RuntimeContext,
    params: crate::action::params::MarkThreadReadParams,
) {
    spawn_thread_post_effect(ctx, PostEffect::MarkThreadRead(params));
}

fn spawn_send_thread_reply(ctx: &RuntimeContext, params: ThreadReplyParams) {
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
        move |err, env| reply_error_action(&err, env, generation, channel_id, root_post_id),
    );
}

async fn fetch_list(
    api: ChatClient,
    params: ThreadsListLoadParams,
    known_users: Arc<HashSet<Uuid>>,
    env_display: String,
) -> Action {
    let append = params.before.is_some();
    let (generation, request_id, filter) = (params.generation, params.request_id, params.filter);
    let query = ThreadListQuery {
        unread: filter.is_unread(),
        per_page: Some(THREADS_PAGE_SIZE),
        before: params.before,
    };
    match load_threads_list(
        &api,
        &params.subdomain,
        params.team_id,
        &query,
        &known_users,
    )
    .await
    {
        Ok((response, users)) => Action::Thread(ThreadAction::ListLoaded {
            generation,
            request_id,
            filter,
            append,
            response: Box::new(response),
            users,
        }),
        Err(err) => list_load_error_action(&err, &env_display, generation, request_id),
    }
}

fn list_load_error_action(err: &LoadError, env: &str, generation: u64, request_id: u64) -> Action {
    unauthorized_action(err, env, generation).unwrap_or(Action::Thread(
        ThreadAction::ListLoadFailed {
            generation,
            request_id,
            message: format_load_error(err),
        },
    ))
}
