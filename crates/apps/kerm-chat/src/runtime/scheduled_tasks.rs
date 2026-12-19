//! Async runtime tasks for scheduled-post listing, creation, update, deletion, and send-now.

use std::collections::BTreeMap;

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::{
        post::CreatePostRequest,
        scheduled::{CreateScheduledPostRequest, UpdateScheduledPostRequest},
    },
};
use kerm_chat_core::loader::{
    LoadError, LoadErrorKind, ScheduledPostMutation, ScheduledPostOutcome,
    apply_scheduled_post_mutation, load_scheduled_posts, send_scheduled_post_now,
    upload_pending_attachments,
};
use rust_i18n::t;
use uuid::Uuid;

use super::{RuntimeContext, error_map::auth_failed_action};
use crate::{
    action::{Action, PostEffect, ScheduledAction},
    i18n::format_load_error,
};

pub(super) async fn load_scheduled_posts_action(
    api: &ChatClient,
    generation: u64,
    subdomain: Subdomain,
    team_id: Uuid,
) -> Option<Action> {
    let posts = load_scheduled_posts(api, &subdomain, team_id).await;
    Some(Action::Scheduled(ScheduledAction::ListLoaded {
        generation,
        posts,
    }))
}

pub(super) fn spawn_scheduled_post_effect(ctx: &RuntimeContext, effect: PostEffect) {
    ctx.spawn_api_action(move |api, env_path| async move {
        run_scheduled_effect(&api, &env_path, effect).await
    });
}

async fn run_scheduled_effect(
    api: &ChatClient,
    env_path: &str,
    effect: PostEffect,
) -> Option<Action> {
    let (generation, outcome) = execute_scheduled_effect(api, effect).await?;
    Some(match outcome {
        Ok(scheduled_action) => Action::Scheduled(scheduled_action),
        Err(err) => map_scheduled_error(&err, env_path, generation),
    })
}

async fn execute_scheduled_effect(
    api: &ChatClient,
    effect: PostEffect,
) -> Option<(u64, Result<ScheduledAction, LoadError>)> {
    match effect {
        PostEffect::CreateScheduledPost(p) => {
            let generation = p.generation;
            Some((generation, run_create_scheduled(api, *p).await))
        }
        PostEffect::UpdateScheduledPost(p) => {
            let generation = p.generation;
            Some((generation, run_update_scheduled(api, *p).await))
        }
        PostEffect::DeleteScheduledPost(p) => {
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
            Some((p.generation, res))
        }
        PostEffect::SendScheduledNow(p) => {
            let body = CreatePostRequest {
                channel_id: p.channel_id,
                message: p.message,
                root_id: p.root_id,
                file_ids: p.file_ids,
            };
            let res = send_scheduled_post_now(api, &p.subdomain, p.scheduled_id, &body)
                .await
                .map(|post| ScheduledAction::SentNow {
                    generation: p.generation,
                    scheduled_id: p.scheduled_id,
                    post: Box::new(post),
                });
            Some((p.generation, res))
        }
        _ => None,
    }
}

async fn run_update_scheduled(
    api: &ChatClient,
    p: crate::action::params::UpdateScheduledPostParams,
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
    p: crate::action::params::CreateScheduledPostParams,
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

fn map_scheduled_error(err: &LoadError, env_path: &str, generation: u64) -> Action {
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
        message,
    })
}
