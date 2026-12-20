//! Asynchronous status, post edit/delete, and reaction mutation task spawners.

use kerm_chat_api::{
    ApiError, ChatClient, Subdomain,
    models::{
        command::ExecuteCommandRequest,
        user::{CustomStatus, PresenceState},
    },
};
use kerm_chat_core::loader::{
    LoadError, add_reaction, classify_api_error, clear_my_custom_status, delete_post, edit_post,
    remove_reaction, set_my_custom_status, update_channel_category, update_channel_notify_props,
    update_my_status,
};
use kerm_tui::sanitize_terminal_text;
use uuid::Uuid;

use super::{RuntimeContext, load_error_to_action_with, unauthorized_action};
use crate::action::{
    Action, PostAction, WorkspaceAction,
    params::{
        CategoryUpdateParams, ChannelNotifyPropsParams, ExecuteCommandParams, ReactionParams,
    },
};

pub(super) fn spawn_update_status(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    user_id: Uuid,
    status: PresenceState,
) {
    ctx.spawn_api_result(
        generation,
        None,
        move |api| async move { update_my_status(&api, &subdomain, user_id, status).await },
        move |updated| {
            Action::Workspace(WorkspaceAction::StatusUpdated {
                generation,
                status: updated,
            })
        },
    );
}

pub(super) fn spawn_set_custom_status(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    status: CustomStatus,
) {
    ctx.spawn_api_result(
        generation,
        None,
        move |api| async move {
            set_my_custom_status(&api, &subdomain, &status)
                .await
                .map(|()| status)
        },
        move |status| {
            Action::Workspace(WorkspaceAction::CustomStatusUpdated {
                generation,
                status: Some(status),
            })
        },
    );
}

pub(super) fn spawn_clear_custom_status(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
) {
    ctx.spawn_api_result(
        generation,
        None,
        move |api| async move { clear_my_custom_status(&api, &subdomain).await },
        move |()| {
            Action::Workspace(WorkspaceAction::CustomStatusUpdated {
                generation,
                status: None,
            })
        },
    );
}

pub(super) fn spawn_edit_post(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    post_id: Uuid,
    message: String,
) {
    ctx.spawn_api_result(
        generation,
        None,
        move |api| async move { edit_post(&api, &subdomain, post_id, message).await },
        |post| Action::Post(PostAction::Updated(Box::new(post))),
    );
}

pub(super) fn spawn_delete_post(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    channel_id: Uuid,
    post_id: Uuid,
) {
    ctx.spawn_api_result(
        generation,
        Some(channel_id),
        move |api| async move { delete_post(&api, &subdomain, post_id).await },
        move |()| {
            Action::Post(PostAction::Deleted {
                channel_id,
                post_id,
            })
        },
    );
}

pub(super) fn spawn_add_reaction(ctx: &RuntimeContext, params: ReactionParams) {
    ctx.spawn_api_result(
        params.generation,
        None,
        move |api| async move {
            add_reaction(
                &api,
                &params.subdomain,
                params.user_id,
                params.post_id,
                params.emoji_name,
            )
            .await
        },
        |reaction| Action::Post(PostAction::ReactionAdded(reaction)),
    );
}

pub(super) fn spawn_remove_reaction(ctx: &RuntimeContext, params: ReactionParams) {
    ctx.spawn_api_result(
        params.generation,
        None,
        move |api| async move {
            remove_reaction(&api, &params.subdomain, params.post_id, &params.emoji_name)
                .await
                .map(|()| (params.post_id, params.user_id, params.emoji_name))
        },
        |(post_id, user_id, emoji_name)| {
            Action::Post(PostAction::ReactionRemoved {
                post_id,
                user_id,
                emoji_name,
            })
        },
    );
}

pub(super) fn spawn_update_channel_notify_props(
    ctx: &RuntimeContext,
    params: ChannelNotifyPropsParams,
) {
    let (generation, request, origin) = (params.generation, params.request, params.origin);
    let channel_id = request.channel_id;
    let ok_action = Action::Workspace(WorkspaceAction::ChannelNotifyPropsUpdated {
        generation,
        request,
        origin,
    });
    ctx.spawn_api_result_or(
        move |api| async move {
            update_channel_notify_props(&api, &params.subdomain, &request).await
        },
        move |()| ok_action,
        move |err, env| channel_notify_props_failed_action(&err, env, generation, channel_id),
    );
}

fn channel_notify_props_failed_action(
    err: &LoadError,
    env: &str,
    generation: u64,
    channel_id: Uuid,
) -> Action {
    if let Some(auth) = unauthorized_action(err, env, generation) {
        return auth;
    }
    Action::Workspace(WorkspaceAction::ChannelNotifyPropsFailed {
        generation,
        channel_id,
        message: crate::i18n::format_load_error(err),
    })
}

pub(super) fn dispatch_status_effect(ctx: &RuntimeContext, effect: crate::action::StatusEffect) {
    match effect {
        crate::action::StatusEffect::Update {
            generation,
            subdomain,
            user_id,
            status,
        } => spawn_update_status(ctx, generation, subdomain, user_id, status),
        crate::action::StatusEffect::SetCustom {
            generation,
            subdomain,
            status,
        } => spawn_set_custom_status(ctx, generation, subdomain, status),
        crate::action::StatusEffect::ClearCustom {
            generation,
            subdomain,
        } => spawn_clear_custom_status(ctx, generation, subdomain),
    }
}

pub(super) fn spawn_update_category(ctx: &RuntimeContext, params: CategoryUpdateParams) {
    let CategoryUpdateParams {
        generation,
        subdomain,
        team_id,
        category,
        rollback_collapsed,
        origin,
    } = params;
    let category_id = category.id.clone();
    ctx.spawn_api_result_or(
        move |api| async move { update_channel_category(&api, &subdomain, team_id, &category).await },
        move |updated| category_updated_action(generation, updated, origin),
        move |err, env| {
            category_update_failed_action(&err, env, generation, category_id, rollback_collapsed)
        },
    );
}

const fn category_updated_action(
    generation: u64,
    category: kerm_chat_api::models::channel::ChannelCategory,
    origin: crate::action::params::CategoryUpdateOrigin,
) -> Action {
    Action::Workspace(WorkspaceAction::CategoryUpdated {
        generation,
        category,
        origin,
    })
}

fn category_update_failed_action(
    err: &LoadError,
    env: &str,
    generation: u64,
    category_id: String,
    rollback_collapsed: Option<bool>,
) -> Action {
    if let Some(auth) = unauthorized_action(err, env, generation) {
        return auth;
    }
    Action::Workspace(WorkspaceAction::CategoryUpdateFailed {
        generation,
        category_id,
        rollback_collapsed,
        message: crate::i18n::format_load_error(err),
    })
}

pub(super) fn spawn_execute_command(ctx: &RuntimeContext, params: ExecuteCommandParams) {
    ctx.spawn_api_action(move |api, env| async move {
        Some(execute_command_action(&api, &env, params).await)
    });
}

async fn execute_command_action(
    api: &ChatClient,
    env_display: &str,
    params: ExecuteCommandParams,
) -> Action {
    let req = ExecuteCommandRequest {
        channel_id: params.channel_id,
        team_id: params.team_id,
        command: params.command,
        root_id: params.root_id,
    };
    match api.execute_command(&params.subdomain, &req).await {
        Ok(response) => Action::Workspace(WorkspaceAction::CommandExecuted {
            generation: params.generation,
            channel_id: params.channel_id,
            root_id: params.root_id,
            command_name: params.command_name,
            response: Box::new(response),
        }),
        Err(ApiError::HttpStatus { status: 404, .. }) => {
            Action::Workspace(WorkspaceAction::CommandFailed {
                generation: params.generation,
                command_name: params.command_name,
                not_found: true,
                message: String::new(),
            })
        }
        Err(err) => {
            command_error_to_action(&err, env_display, params.generation, params.command_name)
        }
    }
}

fn command_error_to_action(
    err: &ApiError,
    env_display: &str,
    generation: u64,
    command_name: String,
) -> Action {
    tracing::warn!(command = %command_name, error = ?err, "server slash command failed");
    let load_err = LoadError::from_api_error(err, classify_api_error(err));
    load_error_to_action_with(&load_err, env_display, generation, |fallback| {
        let message = match err {
            ApiError::HttpStatus { message, .. } => {
                let clean = sanitize_terminal_text(message);
                let trimmed = clean.trim();
                if trimmed.is_empty() {
                    fallback
                } else {
                    trimmed.to_owned()
                }
            }
            _ => fallback,
        };
        Action::Workspace(WorkspaceAction::CommandFailed {
            generation,
            command_name,
            not_found: false,
            message,
        })
    })
}
