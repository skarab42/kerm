//! Asynchronous kChat API loaders for post acknowledgements.

use kerm_chat_api::{ChatClient, Subdomain, models::post::PostAcknowledgement};
use tracing::info;
use uuid::Uuid;

use super::super::{LoadError, errors::call_api};

/// Records an acknowledgement by `user_id` on `post_id`
/// (`POST /api/v4/users/:userId/posts/:postId/ack`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn acknowledge_post(
    api: &ChatClient,
    subdomain: &Subdomain,
    user_id: Uuid,
    post_id: Uuid,
) -> Result<PostAcknowledgement, LoadError> {
    match call_api(
        "acknowledge_post",
        api.acknowledge_post(subdomain, user_id, post_id),
    )
    .await
    {
        Ok(ack) => {
            info!(
                %post_id,
                %user_id,
                acknowledged_at = ack.acknowledged_at,
                "post acknowledged"
            );
            Ok(ack)
        }
        Err(err) => Err(err),
    }
}

/// Removes `user_id`'s acknowledgement from `post_id`
/// (`DELETE /api/v4/users/:userId/posts/:postId/ack`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn unacknowledge_post(
    api: &ChatClient,
    subdomain: &Subdomain,
    user_id: Uuid,
    post_id: Uuid,
) -> Result<(), LoadError> {
    let result = call_api(
        "unacknowledge_post",
        api.unacknowledge_post(subdomain, user_id, post_id),
    )
    .await;
    if result.is_ok() {
        info!(%post_id, %user_id, "post unacknowledged");
    }
    result
}
