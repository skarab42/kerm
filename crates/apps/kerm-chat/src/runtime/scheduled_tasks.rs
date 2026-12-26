//! Async runtime tasks for scheduled-post listing, creation, update, deletion, and send-now.

use std::collections::BTreeMap;

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::{
        post::{CreatePostMetadata, CreatePostRequest},
        scheduled::{CreateScheduledPostRequest, UpdateScheduledPostRequest},
    },
};
use kerm_chat_core::{
    loader::{
        LoadError, LoadErrorKind, ScheduledPostMutation, ScheduledPostOutcome,
        apply_scheduled_post_mutation, load_scheduled_posts, send_scheduled_post_now,
        upload_pending_attachments,
    },
    messages::normalize_scoped_priority,
};
use rust_i18n::t;
use uuid::Uuid;

use super::{RuntimeContext, error_map::auth_failed_action};
use crate::{
    action::{
        Action, ScheduledAction,
        params::{
            CreateScheduledPostParams, DeleteScheduledPostParams, SendScheduledNowParams,
            UpdateScheduledPostParams,
        },
    },
    i18n::format_load_error,
};

pub(super) struct LoadScheduledPostsTask {
    pub(super) generation: u64,
    pub(super) request_id: u64,
    pub(super) subdomain: Subdomain,
    pub(super) team_id: Uuid,
}

pub(super) enum ScheduledPostEffect {
    Create(Box<CreateScheduledPostParams>),
    Update(Box<UpdateScheduledPostParams>),
    Delete(DeleteScheduledPostParams),
    SendNow(Box<SendScheduledNowParams>),
}

pub(super) fn spawn_load_scheduled_posts(
    ctx: &RuntimeContext,
    (generation, request_id, subdomain, team_id): (u64, u64, Subdomain, Uuid),
) {
    let task = LoadScheduledPostsTask {
        generation,
        request_id,
        subdomain,
        team_id,
    };
    ctx.spawn_api_action(move |api, env_path| async move {
        load_scheduled_posts_action(&api, &env_path, task).await
    });
}

pub(super) async fn load_scheduled_posts_action(
    api: &ChatClient,
    env_path: &str,
    task: LoadScheduledPostsTask,
) -> Option<Action> {
    match load_scheduled_posts(api, &task.subdomain, task.team_id).await {
        Ok(posts) => Some(Action::Scheduled(ScheduledAction::ListLoaded {
            generation: task.generation,
            request_id: task.request_id,
            posts,
        })),
        Err(err) if err.is_unauthorized() => Some(auth_failed_action(
            task.generation,
            format_load_error(&err),
            env_path,
        )),
        Err(err) => {
            tracing::warn!(
                subdomain = %task.subdomain,
                team_id = %task.team_id,
                error = %err,
                "failed to refresh scheduled posts; keeping cached entries"
            );
            None
        }
    }
}

pub(super) fn spawn_scheduled_post_effect(ctx: &RuntimeContext, effect: ScheduledPostEffect) {
    ctx.spawn_api_action(move |api, env_path| async move {
        run_scheduled_effect(&api, &env_path, effect).await
    });
}

async fn run_scheduled_effect(
    api: &ChatClient,
    env_path: &str,
    effect: ScheduledPostEffect,
) -> Option<Action> {
    let (generation, send_now_id, outcome) = execute_scheduled_effect(api, effect).await;
    Some(match outcome {
        Ok(scheduled_action) => Action::Scheduled(scheduled_action),
        Err(err) => map_scheduled_error(&err, env_path, generation, send_now_id),
    })
}

async fn execute_scheduled_effect(
    api: &ChatClient,
    effect: ScheduledPostEffect,
) -> (u64, Option<Uuid>, Result<ScheduledAction, LoadError>) {
    match effect {
        ScheduledPostEffect::Create(p) => (p.generation, None, run_create_scheduled(api, *p).await),
        ScheduledPostEffect::Update(p) => (p.generation, None, run_update_scheduled(api, *p).await),
        ScheduledPostEffect::Delete(p) => {
            let res = apply_scheduled_post_mutation(
                api,
                &p.subdomain,
                ScheduledPostMutation::Delete(p.id),
            )
            .await
            .map(|_| ScheduledAction::Deleted {
                generation: p.generation,
                id: p.id,
            });
            (p.generation, None, res)
        }
        ScheduledPostEffect::SendNow(p) => {
            let metadata = normalize_scoped_priority(p.root_id, p.priority)
                .map(|priority| CreatePostMetadata { priority });
            let body = CreatePostRequest {
                channel_id: p.channel_id,
                message: p.message,
                root_id: p.root_id,
                file_ids: p.file_ids,
                metadata,
            };
            let res = send_scheduled_post_now(api, &p.subdomain, p.scheduled_id, &body)
                .await
                .map(|out| ScheduledAction::SentNow {
                    generation: p.generation,
                    scheduled_id: p.scheduled_id,
                    post: Box::new(out.post),
                    delete_failed: out.delete_failed,
                });
            (p.generation, Some(p.scheduled_id), res)
        }
    }
}

async fn run_update_scheduled(
    api: &ChatClient,
    p: UpdateScheduledPostParams,
) -> Result<ScheduledAction, LoadError> {
    let body = UpdateScheduledPostRequest {
        id: p.id,
        user_id: p.user_id,
        channel_id: p.channel_id,
        root_id: p.root_id.map_or_else(String::new, |id| id.to_string()),
        message: p.message,
        file_ids: p.file_ids,
        props: p.props,
        scheduled_at: p.scheduled_at,
        priority: p.priority,
    };
    let out = apply_scheduled_post_mutation(
        api,
        &p.subdomain,
        ScheduledPostMutation::Update {
            id: p.id,
            request: body,
        },
    )
    .await?;
    Ok(match out {
        ScheduledPostOutcome::Saved(post) => ScheduledAction::Updated {
            generation: p.generation,
            post: Box::new(post),
        },
        ScheduledPostOutcome::Deleted(id) => ScheduledAction::Deleted {
            generation: p.generation,
            id,
        },
    })
}

async fn run_create_scheduled(
    api: &ChatClient,
    p: CreateScheduledPostParams,
) -> Result<ScheduledAction, LoadError> {
    let file_ids = if p.attachments.is_empty() {
        Vec::new()
    } else {
        upload_pending_attachments(api, &p.subdomain, p.channel_id, p.attachments).await?
    };
    let body = CreateScheduledPostRequest {
        user_id: p.user_id,
        channel_id: p.channel_id,
        root_id: p.root_id.map_or_else(String::new, |id| id.to_string()),
        message: p.message,
        file_ids,
        props: BTreeMap::new(),
        scheduled_at: p.scheduled_at,
        priority: p.priority,
    };
    let out = apply_scheduled_post_mutation(api, &p.subdomain, ScheduledPostMutation::Create(body))
        .await?;
    Ok(match out {
        ScheduledPostOutcome::Saved(post) => ScheduledAction::Created {
            generation: p.generation,
            post: Box::new(post),
            source: p.source,
        },
        ScheduledPostOutcome::Deleted(id) => ScheduledAction::Deleted {
            generation: p.generation,
            id,
        },
    })
}

fn map_scheduled_error(
    err: &LoadError,
    env_path: &str,
    generation: u64,
    send_now_id: Option<Uuid>,
) -> Action {
    if err.is_unauthorized() {
        return auth_failed_action(generation, format_load_error(err), env_path);
    }
    let message = if err.kind == LoadErrorKind::Forbidden {
        t!("scheduled.error_forbidden").into_owned()
    } else {
        format_load_error(err)
    };
    Action::Scheduled(ScheduledAction::Failed {
        generation,
        send_now_id,
        message,
    })
}
