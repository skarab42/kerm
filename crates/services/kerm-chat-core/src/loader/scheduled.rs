//! Asynchronous kChat scheduled-post loaders and mutation helpers.

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::{
        post::{CreatePostRequest, Post},
        scheduled::{CreateScheduledPostRequest, ScheduledPost, UpdateScheduledPostRequest},
    },
};
use uuid::Uuid;

use super::{LoadError, errors::call_api};

/// Mutation operation targeting a scheduled post in kChat.
#[derive(Debug)]
pub enum ScheduledPostMutation {
    /// Create a new scheduled post (`POST /api/v4/posts/schedule`).
    Create(CreateScheduledPostRequest),
    /// Update an existing scheduled post (`PUT /api/v4/posts/schedule/{id}`).
    Update {
        /// Scheduled post UUID.
        id: Uuid,
        /// Updated request payload.
        request: UpdateScheduledPostRequest,
    },
    /// Delete/cancel an existing scheduled post (`DELETE /api/v4/posts/schedule/{id}`).
    Delete(Uuid),
}

/// Outcome of [`apply_scheduled_post_mutation`].
#[derive(Debug)]
pub enum ScheduledPostOutcome {
    /// Server-confirmed scheduled post from create or update.
    Saved(ScheduledPost),
    /// Confirmed deletion of the scheduled post ID.
    Deleted(Uuid),
}

/// Outcome of [`send_scheduled_post_now`].
#[derive(Debug)]
pub struct SendScheduledNowOutcome {
    /// Immediately published post returned by `POST /api/v4/posts`.
    pub post: Post,
    /// `true` when the follow-up `DELETE /api/v4/posts/schedule/{id}` failed so the caller can
    /// warn the user and keep the schedule entry actionable for retry.
    pub delete_failed: bool,
}

/// Fetches scheduled posts for `team_id` (including direct channels).
///
/// # Errors
///
/// Returns [`LoadError`] on transport, HTTP, or decoding failure.
pub async fn load_scheduled_posts(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
) -> Result<Vec<ScheduledPost>, LoadError> {
    let request = api.list_scheduled_posts(subdomain, team_id);
    call_api("list_scheduled_posts", request).await
}

/// Executes a scheduled-post create, update, or delete mutation.
///
/// # Errors
///
/// Returns [`LoadError`] (preserving [`super::LoadErrorKind::Forbidden`] on HTTP `403`).
pub async fn apply_scheduled_post_mutation(
    api: &ChatClient,
    subdomain: &Subdomain,
    mutation: ScheduledPostMutation,
) -> Result<ScheduledPostOutcome, LoadError> {
    match mutation {
        ScheduledPostMutation::Create(req) => call_api(
            "create_scheduled_post",
            api.create_scheduled_post(subdomain, &req),
        )
        .await
        .map(ScheduledPostOutcome::Saved),
        ScheduledPostMutation::Update { id, request } => call_api(
            "update_scheduled_post",
            api.update_scheduled_post(subdomain, id, &request),
        )
        .await
        .map(ScheduledPostOutcome::Saved),
        ScheduledPostMutation::Delete(id) => call_api(
            "delete_scheduled_post",
            api.delete_scheduled_post(subdomain, id),
        )
        .await
        .map(|()| ScheduledPostOutcome::Deleted(id)),
    }
}

/// Immediately publishes a scheduled post (`POST /api/v4/posts`) and deletes its scheduled entry.
///
/// # Errors
///
/// Returns [`LoadError`] if creating the post fails. If deleting the scheduled entry fails after
/// the post was already published, the warning is logged and [`SendScheduledNowOutcome`] is
/// returned with `delete_failed: true`.
pub async fn send_scheduled_post_now(
    api: &ChatClient,
    subdomain: &Subdomain,
    scheduled_id: Uuid,
    body: &CreatePostRequest,
) -> Result<SendScheduledNowOutcome, LoadError> {
    let post = call_api("send_scheduled_now", api.create_post(subdomain, body)).await?;
    let delete_failed = if let Err(err) = api.delete_scheduled_post(subdomain, scheduled_id).await {
        tracing::warn!(
            subdomain = %subdomain,
            %scheduled_id,
            post_id = %post.id,
            error = ?err,
            "published scheduled post immediately but failed to remove schedule entry"
        );
        true
    } else {
        false
    };
    Ok(SendScheduledNowOutcome {
        post,
        delete_failed,
    })
}
