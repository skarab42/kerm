//! Runtime tasks for `PostEffect::MarkAllRead` and `PostEffect::MarkChannelsRead`.

use kerm_chat_core::loader::{mark_all_read, mark_channels_read};

use super::{RuntimeContext, load_error_to_action_with};
use crate::action::{
    Action, PostAction, WorkspaceAction,
    params::{MarkAllReadParams, MarkChannelsReadParams},
};

pub(super) fn spawn_mark_all_read(ctx: &RuntimeContext, params: MarkAllReadParams) {
    let MarkAllReadParams {
        generation,
        subdomain,
        team_id,
        channel_ids,
        include_threads,
    } = params;
    ctx.spawn_api_action(move |api, _env_display| async move {
        let failed_count =
            mark_all_read(&api, &subdomain, team_id, channel_ids, include_threads).await;
        Some(Action::Post(PostAction::MarkAllReadCompleted {
            generation,
            failed_count,
        }))
    });
}

pub(super) fn spawn_mark_channels_read(ctx: &RuntimeContext, params: MarkChannelsReadParams) {
    let generation = params.generation;
    ctx.spawn_api_action(move |api, env_display| async move {
        let action = match mark_channels_read(&api, &params.subdomain, &params.channel_ids).await {
            Ok(_) => Action::Workspace(WorkspaceAction::ChannelsMarkedRead {
                generation,
                category_title: params.category_title,
                channel_ids: params.channel_ids,
            }),
            Err(err) => {
                let to_err = |message| WorkspaceAction::ChannelsMarkReadFailed {
                    generation,
                    message,
                };
                load_error_to_action_with(&err, &env_display, generation, |m| {
                    Action::Workspace(to_err(m))
                })
            }
        };
        Some(action)
    });
}
