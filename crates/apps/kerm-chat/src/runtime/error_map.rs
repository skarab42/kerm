//! Helpers mapping API/loader failures into TEA [`Action`] values.

use kerm_chat_core::loader::LoadError;
use uuid::Uuid;

use crate::{
    action::{Action, WorkspaceAction},
    i18n::format_load_error,
};

pub(super) fn auth_failed_action(
    generation: u64,
    reason: String,
    env_path: impl Into<String>,
) -> Action {
    Action::Workspace(WorkspaceAction::AuthFailed {
        generation,
        reason,
        env_path_display: env_path.into(),
    })
}

pub(super) fn unauthorized_action(
    err: &LoadError,
    env_path_display: &str,
    generation: u64,
) -> Option<Action> {
    err.is_unauthorized()
        .then(|| auth_failed_action(generation, format_load_error(err), env_path_display))
}

pub(super) fn load_error_to_action_with(
    err: &LoadError,
    env_path_display: &str,
    generation: u64,
    on_other: impl FnOnce(String) -> Action,
) -> Action {
    let message = format_load_error(err);
    if err.is_unauthorized() {
        auth_failed_action(generation, message, env_path_display)
    } else {
        on_other(message)
    }
}

pub(super) fn load_error_to_action(
    err: &LoadError,
    env_path_display: &str,
    generation: u64,
    channel_id: Option<Uuid>,
    request_id: Option<u64>,
) -> Action {
    load_error_to_action_with(err, env_path_display, generation, |message| {
        Action::Workspace(WorkspaceAction::ApiError {
            generation,
            channel_id,
            request_id,
            message,
        })
    })
}
