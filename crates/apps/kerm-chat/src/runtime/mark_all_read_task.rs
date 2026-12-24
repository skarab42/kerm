//! Bounded-concurrency runtime task for `PostEffect::MarkAllRead`.

use kerm_chat_core::loader::mark_all_read;

use super::RuntimeContext;
use crate::action::{Action, PostAction, params::MarkAllReadParams};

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
