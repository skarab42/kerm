//! Asynchronous status, post edit/delete, and reaction mutation task spawners.

use kerm_chat_api::{
    Subdomain,
    models::user::{CustomStatus, PresenceState},
};
use uuid::Uuid;

use super::{RuntimeContext, load_error_to_action, send_action};
use crate::{
    action::Action,
    loader::{
        add_reaction, clear_my_custom_status, delete_post, edit_post, remove_reaction,
        set_my_custom_status, update_my_status,
    },
};

pub(super) struct ReactionParams {
    pub(super) generation: u64,
    pub(super) subdomain: Subdomain,
    pub(super) user_id: Uuid,
    pub(super) post_id: Uuid,
    pub(super) emoji_name: String,
}

pub(super) fn spawn_update_status(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    user_id: Uuid,
    status: PresenceState,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let action = match update_my_status(&api, &subdomain, user_id, status).await {
            Ok(updated) => Action::StatusUpdated {
                generation,
                status: updated,
            },
            Err(err) => load_error_to_action(err, env_display, generation, None, None),
        };
        send_action(&tx, action).await;
    });
}

pub(super) fn spawn_set_custom_status(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    status: CustomStatus,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let action = match set_my_custom_status(&api, &subdomain, &status).await {
            Ok(()) => Action::CustomStatusUpdated {
                generation,
                status: Some(status),
            },
            Err(err) => load_error_to_action(err, env_display, generation, None, None),
        };
        send_action(&tx, action).await;
    });
}

pub(super) fn spawn_clear_custom_status(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let action = match clear_my_custom_status(&api, &subdomain).await {
            Ok(()) => Action::CustomStatusUpdated {
                generation,
                status: None,
            },
            Err(err) => load_error_to_action(err, env_display, generation, None, None),
        };
        send_action(&tx, action).await;
    });
}

pub(super) fn spawn_edit_post(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    post_id: Uuid,
    message: String,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let action = match edit_post(&api, &subdomain, post_id, message).await {
            Ok(post) => Action::PostUpdated(Box::new(post)),
            Err(err) => load_error_to_action(err, env_display, generation, None, None),
        };
        send_action(&tx, action).await;
    });
}

pub(super) fn spawn_delete_post(
    ctx: &RuntimeContext,
    generation: u64,
    subdomain: Subdomain,
    channel_id: Uuid,
    post_id: Uuid,
) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let action = match delete_post(&api, &subdomain, post_id).await {
            Ok(()) => Action::PostDeleted {
                channel_id,
                post_id,
            },
            Err(err) => load_error_to_action(err, env_display, generation, Some(channel_id), None),
        };
        send_action(&tx, action).await;
    });
}

pub(super) fn spawn_add_reaction(ctx: &RuntimeContext, params: ReactionParams) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let action = match add_reaction(
            &api,
            &params.subdomain,
            params.user_id,
            params.post_id,
            params.emoji_name,
        )
        .await
        {
            Ok(reaction) => Action::ReactionAdded(reaction),
            Err(err) => load_error_to_action(err, env_display, params.generation, None, None),
        };
        send_action(&tx, action).await;
    });
}

pub(super) fn spawn_remove_reaction(ctx: &RuntimeContext, params: ReactionParams) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let tx = ctx.tx.clone();
    let env_display = ctx.store.env_path().display().to_string();
    tokio::spawn(async move {
        let action = match remove_reaction(
            &api,
            &params.subdomain,
            params.post_id,
            &params.emoji_name,
        )
        .await
        {
            Ok(()) => Action::ReactionRemoved {
                post_id: params.post_id,
                user_id: params.user_id,
                emoji_name: params.emoji_name,
            },
            Err(err) => load_error_to_action(err, env_display, params.generation, None, None),
        };
        send_action(&tx, action).await;
    });
}
