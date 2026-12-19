//! Asynchronous status, post edit/delete, and reaction mutation task spawners.

use kerm_chat_api::{
    Subdomain,
    models::user::{CustomStatus, PresenceState},
};
use kerm_chat_core::loader::{
    add_reaction, clear_my_custom_status, delete_post, edit_post, remove_reaction,
    set_my_custom_status, update_category_mute, update_channel_notify_props, update_my_status,
};
use uuid::Uuid;

use super::{RuntimeContext, unauthorized_action};
use crate::action::{
    Action, PostAction, WorkspaceAction,
    params::{CategoryMuteParams, ChannelNotifyPropsParams, ReactionParams},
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
    err: &kerm_chat_core::loader::LoadError,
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

pub(super) fn spawn_update_category_mute(ctx: &RuntimeContext, params: CategoryMuteParams) {
    let generation = params.generation;
    ctx.spawn_api_result(
        generation,
        None,
        move |api| async move {
            let category =
                update_category_mute(&api, &params.subdomain, params.team_id, &params.category)
                    .await?;
            Ok(WorkspaceAction::CategoryMuteUpdated {
                generation,
                category,
            })
        },
        Action::Workspace,
    );
}
