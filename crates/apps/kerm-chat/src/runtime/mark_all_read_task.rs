//! Bounded-concurrency runtime task for `PostEffect::MarkAllRead`.

use futures_util::stream::{self, StreamExt};
use kerm_chat_api::{ChatClient, Subdomain};
use uuid::Uuid;

use super::RuntimeContext;
use crate::action::{Action, PostAction, params::MarkAllReadParams};

/// Maximum number of concurrent `view_channel` API calls issued during mark-all-read.
const MARK_ALL_READ_CONCURRENCY: usize = 4;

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
            run_mark_all_read(&api, &subdomain, team_id, channel_ids, include_threads).await;
        Some(Action::Post(PostAction::MarkAllReadCompleted {
            generation,
            failed_count,
        }))
    });
}

async fn run_mark_all_read(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    channel_ids: Vec<Uuid>,
    include_threads: bool,
) -> usize {
    let mut failed_count: usize = stream::iter(channel_ids)
        .map(|channel_id| async move {
            match api.view_channel(subdomain, channel_id, None).await {
                Ok(_) => 0usize,
                Err(err) => {
                    tracing::warn!(
                        %channel_id,
                        error = %err,
                        "failed to mark channel as read during mark-all-read"
                    );
                    1usize
                }
            }
        })
        .buffer_unordered(MARK_ALL_READ_CONCURRENCY)
        .fold(0usize, |acc, failed| async move { acc + failed })
        .await;

    if include_threads && let Err(err) = api.mark_all_threads_read(subdomain, team_id).await {
        tracing::warn!(
            %team_id,
            error = %err,
            "failed to mark all threads as read during mark-all-read"
        );
        failed_count += 1;
    }

    failed_count
}
