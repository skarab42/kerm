//! Asynchronous kChat HTTP API task spawners invoked by the TEA runtime.

use std::{collections::HashSet, sync::Arc};

use kerm_chat_api::{ChatClient, PostPageCursor, Subdomain};
use kerm_chat_core::loader::{
    get_post, load_channel_posts, mark_channel_viewed, mark_post_unread, refresh_channels,
    refresh_statuses, send_post,
};
use uuid::Uuid;

use super::{
    RuntimeContext, context::CoalesceMode, load_error_to_action, load_error_to_action_with,
    send_action, thread_tasks::post_or_reply_sent_action, unauthorized_action,
};
use crate::action::{
    Action, DraftClearPolicy, PostAction, WorkspaceAction,
    params::{MarkPostUnreadParams, PostLoadParams},
};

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
    let mode = if params.reset_scroll {
        CoalesceMode::ImmediateClearPending
    } else {
        CoalesceMode::Coalesce
    };
    ctx.spawn_fetch(
        &ctx.posts_refresh,
        mode,
        (params, known_users),
        fetch_channel_posts_action,
    );
}

async fn fetch_channel_posts_action(
    api: ChatClient,
    params: PostLoadParams,
    known_users: Arc<HashSet<Uuid>>,
    env_display: String,
) -> Action {
    let is_around = matches!(params.cursor, PostPageCursor::Around(_));
    match load_channel_posts(
        &api,
        &params.subdomain,
        params.channel_id,
        params.cursor,
        &known_users,
    )
    .await
    {
        Ok((posts, users)) => Action::Post(PostAction::ChannelLoaded {
            channel_id: params.channel_id,
            request_id: params.request_id,
            posts,
            users,
            reset_scroll: params.reset_scroll,
            is_around,
        }),
        Err(err) => load_error_to_action(
            &err,
            &env_display,
            params.generation,
            Some(params.channel_id),
            Some(params.request_id),
        ),
    }
}

pub(super) struct PagedPostsJob {
    pub(super) generation: u64,
    pub(super) subdomain: Subdomain,
    pub(super) channel_id: Uuid,
    pub(super) cursor: PostPageCursor,
    pub(super) request_id: u64,
}

pub(super) fn spawn_load_paged_posts(
    ctx: &RuntimeContext,
    job: PagedPostsJob,
    known_users: &HashSet<Uuid>,
) {
    let known = known_users.clone();
    let is_newer = matches!(job.cursor, PostPageCursor::After(_));
    ctx.spawn_api_action(move |api, env_display| async move {
        let action = match load_channel_posts(
            &api,
            &job.subdomain,
            job.channel_id,
            job.cursor,
            &known,
        )
        .await
        {
            Ok((posts, users)) if is_newer => Action::Post(PostAction::NewerLoaded {
                channel_id: job.channel_id,
                request_id: job.request_id,
                posts,
                users,
            }),
            Ok((posts, users)) => Action::Post(PostAction::OlderLoaded {
                channel_id: job.channel_id,
                request_id: job.request_id,
                posts,
                users,
            }),
            Err(err) => load_error_to_action_with(&err, &env_display, job.generation, |message| {
                if is_newer {
                    Action::Post(PostAction::NewerFailed {
                        channel_id: job.channel_id,
                        request_id: job.request_id,
                        message,
                    })
                } else {
                    Action::Post(PostAction::OlderFailed {
                        channel_id: job.channel_id,
                        request_id: job.request_id,
                        message,
                    })
                }
            }),
        };
        Some(action)
    });
}

pub(super) fn spawn_send_message(
    ctx: &RuntimeContext,
    (generation, subdomain, channel_id): (u64, Subdomain, Uuid),
    message: String,
    draft_policy: DraftClearPolicy,
) {
    ctx.spawn_api_result(
        generation,
        Some(channel_id),
        move |api| async move { send_post(&api, &subdomain, channel_id, message, None).await },
        move |post| post_or_reply_sent_action(generation, None, post, draft_policy),
    );
}

pub(super) fn spawn_refresh_channels(
    ctx: &RuntimeContext,
    params: RefreshChannelsParams,
    known_users: &HashSet<Uuid>,
) {
    let job = RefreshChannelsJob {
        params,
        known_users: known_users.clone(),
    };
    ctx.spawn_coalesced_api_action(
        &ctx.channels_refresh,
        job,
        |api, env_display, next_job| async move {
            run_refresh_channels_once(&api, next_job, &env_display).await
        },
    );
}

async fn run_refresh_channels_once(
    api: &ChatClient,
    job: RefreshChannelsJob,
    env_display: &str,
) -> Option<Action> {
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
        Ok(snapshot) => Some(Action::Workspace(WorkspaceAction::ChannelsRefreshed {
            generation: params.generation,
            snapshot: Box::new(snapshot),
        })),
        Err(err) => unauthorized_action(&err, env_display, params.generation),
    }
}

pub(super) fn spawn_refresh_statuses(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    user_ids: Vec<Uuid>,
) {
    let params = RefreshStatusesParams {
        generation,
        subdomain,
        user_ids,
    };
    ctx.spawn_coalesced_api_action(
        &ctx.statuses_refresh,
        params,
        |api, env_display, next_params| async move {
            run_refresh_statuses_once(&api, next_params, &env_display).await
        },
    );
}

async fn run_refresh_statuses_once(
    api: &ChatClient,
    params: RefreshStatusesParams,
    env_display: &str,
) -> Option<Action> {
    match refresh_statuses(api, &params.subdomain, &params.user_ids).await {
        Ok(statuses) => Some(Action::Workspace(WorkspaceAction::StatusesRefreshed {
            generation: params.generation,
            statuses,
        })),
        Err(err) => unauthorized_action(&err, env_display, params.generation),
    }
}

pub(super) fn spawn_mark_viewed(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    channel_id: Uuid,
    post_id: Uuid,
) {
    let tx = ctx.tx.clone();
    ctx.spawn_api_action(move |api, env_display| async move {
        let Err(err) = mark_channel_viewed(&api, &subdomain, channel_id).await else {
            return None;
        };
        send_action(
            &tx,
            Action::Workspace(WorkspaceAction::MarkViewedFailed {
                channel_id,
                post_id,
            }),
        )
        .await;
        unauthorized_action(&err, &env_display, generation)
    });
}

pub(super) fn spawn_paged_posts_query(
    ctx: &RuntimeContext,
    effect: crate::action::QueryEffect,
    known_users: &HashSet<Uuid>,
) {
    let job = match effect {
        crate::action::QueryEffect::LoadOlderPosts(p) => PagedPostsJob {
            generation: p.generation,
            subdomain: p.subdomain,
            channel_id: p.channel_id,
            cursor: PostPageCursor::Before(p.before),
            request_id: p.request_id,
        },
        crate::action::QueryEffect::LoadNewerPosts(p) => PagedPostsJob {
            generation: p.generation,
            subdomain: p.subdomain,
            channel_id: p.channel_id,
            cursor: PostPageCursor::After(p.after),
            request_id: p.request_id,
        },
        _ => return,
    };
    spawn_load_paged_posts(ctx, job, known_users);
}

const fn jump_loaded_action(
    generation: u64,
    result: Result<Box<kerm_chat_api::models::post::Post>, String>,
) -> Action {
    Action::Post(PostAction::ForJumpLoaded { generation, result })
}

pub(super) fn spawn_load_post_for_jump(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    post_id: Uuid,
) {
    ctx.spawn_api_result_or(
        move |api| async move { get_post(&api, &subdomain, post_id).await },
        move |post| jump_loaded_action(generation, Ok(Box::new(post))),
        move |err, env| {
            load_error_to_action_with(&err, env, generation, |msg| {
                jump_loaded_action(generation, Err(msg))
            })
        },
    );
}

pub(super) fn spawn_mark_post_unread(ctx: &RuntimeContext, params: MarkPostUnreadParams) {
    let MarkPostUnreadParams {
        generation,
        subdomain,
        team_id,
        channel_id,
        user_id,
        post_id,
        prev_unread_divider_at,
    } = params;
    let ok_action = Action::Post(PostAction::MarkedUnread {
        generation,
        subdomain: subdomain.clone(),
        team_id,
    });
    ctx.spawn_api_result_or(
        move |api| async move { mark_post_unread(&api, &subdomain, user_id, post_id).await },
        move |()| ok_action,
        move |err, env| {
            if let Some(auth) = unauthorized_action(&err, env, generation) {
                return auth;
            }
            Action::Post(PostAction::MarkUnreadFailed {
                generation,
                channel_id,
                prev_unread_divider_at,
                message: crate::i18n::format_load_error(&err),
            })
        },
    );
}
