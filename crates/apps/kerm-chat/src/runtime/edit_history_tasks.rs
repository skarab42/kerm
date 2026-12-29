//! Asynchronous Post Edit History load and version restore runtime tasks.

use kerm_chat_api::ChatClient;
use kerm_chat_core::loader::{
    LoadError, LoadErrorReason, load_post_edit_history, restore_post_version,
};
use rust_i18n::t;

use super::{RuntimeContext, unauthorized_action};
use crate::action::{
    Action, PostAction,
    params::{LoadPostEditHistoryParams, RestorePostVersionParams},
};

pub(super) fn spawn_load_post_edit_history(
    ctx: &RuntimeContext,
    params: LoadPostEditHistoryParams,
) {
    ctx.spawn_api_action(move |api, env| async move {
        Some(execute_load_post_edit_history(&api, &env, params).await)
    });
}

async fn execute_load_post_edit_history(
    api: &ChatClient,
    env_display: &str,
    params: LoadPostEditHistoryParams,
) -> Action {
    match load_post_edit_history(api, &params.subdomain, params.post_id).await {
        Ok(revisions) => Action::Post(PostAction::EditHistoryLoaded {
            generation: params.generation,
            request_id: params.request_id,
            post_id: params.post_id,
            result: Ok(revisions),
        }),
        Err(err) => {
            if let Some(auth) = unauthorized_action(&err, env_display, params.generation) {
                return auth;
            }
            Action::Post(PostAction::EditHistoryLoaded {
                generation: params.generation,
                request_id: params.request_id,
                post_id: params.post_id,
                result: Err(format_edit_history_load_error(&err)),
            })
        }
    }
}

pub(super) fn spawn_restore_post_version(ctx: &RuntimeContext, params: RestorePostVersionParams) {
    ctx.spawn_api_action(move |api, env| async move {
        Some(execute_restore_post_version(&api, &env, params).await)
    });
}

async fn execute_restore_post_version(
    api: &ChatClient,
    env_display: &str,
    params: RestorePostVersionParams,
) -> Action {
    match restore_post_version(api, &params.subdomain, params.post_id, params.version_id).await {
        Ok(post) => Action::Post(PostAction::VersionRestored {
            generation: params.generation,
            request_id: params.request_id,
            post_id: params.post_id,
            version_number: params.version_number,
            result: Ok(Box::new(post)),
        }),
        Err(err) => {
            if let Some(auth) = unauthorized_action(&err, env_display, params.generation) {
                return auth;
            }
            Action::Post(PostAction::VersionRestored {
                generation: params.generation,
                request_id: params.request_id,
                post_id: params.post_id,
                version_number: params.version_number,
                result: Err(format_edit_history_restore_error(&err)),
            })
        }
    }
}

pub(crate) fn format_edit_history_load_error(err: &LoadError) -> String {
    let detail = crate::i18n::format_load_error(err);
    t!("edit_history.error_load", detail = detail.as_str()).into_owned()
}

pub(crate) fn format_edit_history_restore_error(err: &LoadError) -> String {
    if let LoadErrorReason::Forbidden(_) = &err.reason {
        t!("edit_history.error_forbidden").into_owned()
    } else {
        let detail = crate::i18n::format_load_error(err);
        t!("edit_history.error_restore", detail = detail.as_str()).into_owned()
    }
}
