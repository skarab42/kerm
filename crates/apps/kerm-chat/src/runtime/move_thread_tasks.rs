//! Asynchronous Move Thread (`POST /api/v4/posts/:postId/move`) runtime task spawner.

use kerm_chat_api::ChatClient;
use kerm_chat_core::loader::{LoadError, LoadErrorReason, move_thread};
use rust_i18n::t;

use super::{RuntimeContext, unauthorized_action};
use crate::action::{Action, PostAction, params::MoveThreadParams};

pub(super) fn spawn_move_thread(ctx: &RuntimeContext, params: MoveThreadParams) {
    ctx.spawn_api_action(move |api, env| async move {
        Some(execute_move_thread(&api, &env, params).await)
    });
}

async fn execute_move_thread(
    api: &ChatClient,
    env_display: &str,
    params: MoveThreadParams,
) -> Action {
    match move_thread(
        api,
        &params.subdomain,
        params.root_post_id,
        params.target_channel_id,
    )
    .await
    {
        Ok(()) => Action::Post(PostAction::ThreadMoved {
            generation: params.generation,
            request_id: params.request_id,
            root_post_id: params.root_post_id,
            source_channel_id: params.source_channel_id,
            target_channel_id: params.target_channel_id,
            target_label: params.target_label,
        }),
        Err(err) => {
            if let Some(auth) = unauthorized_action(&err, env_display, params.generation) {
                return auth;
            }
            Action::Post(PostAction::MoveThreadFailed {
                generation: params.generation,
                request_id: params.request_id,
                message: format_move_thread_error(&err),
            })
        }
    }
}

pub(crate) fn format_move_thread_error(err: &LoadError) -> String {
    match &err.reason {
        LoadErrorReason::Forbidden(_) => t!("move_thread.error_forbidden").into_owned(),
        LoadErrorReason::NotImplemented(_) => t!("move_thread.error_disabled").into_owned(),
        _ => {
            let detail = crate::i18n::format_load_error(err);
            t!("move_thread.error_failed", detail = detail.as_str()).into_owned()
        }
    }
}
