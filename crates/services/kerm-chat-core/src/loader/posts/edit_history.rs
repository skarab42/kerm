//! Asynchronous kChat API loaders for post edit history, version restore, and post info.

#[cfg(test)]
mod tests;

use kerm_chat_api::{ChatClient, Subdomain, models::post::Post};
use tracing::{debug, info};
use uuid::Uuid;

use super::super::{LoadError, errors::call_api};
use crate::edit_history::{PostRevision, normalize_edit_history};

/// Fetches and normalizes the edit history of `post_id`
/// (`GET /api/v4/posts/:postId/edit_history`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn load_post_edit_history(
    api: &ChatClient,
    sub: &Subdomain,
    post_id: Uuid,
) -> Result<Vec<PostRevision>, LoadError> {
    let revisions = normalize_edit_history(
        post_id,
        call_api(
            "get_post_edit_history",
            api.get_post_edit_history(sub, post_id),
        )
        .await?,
    );
    debug!(
        %post_id,
        revisions = revisions.len(),
        "post edit history loaded"
    );
    Ok(revisions)
}

/// Restores a historical revision (`version_id`) of `post_id`
/// (`POST /api/v4/posts/:postId/restore/:versionId`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails (for example `403 Forbidden`
/// when the caller lacks permission to edit the post).
pub async fn restore_post_version(
    api: &ChatClient,
    sub: &Subdomain,
    post_id: Uuid,
    version_id: Uuid,
) -> Result<Post, LoadError> {
    call_api(
        "restore_post_version",
        api.restore_post_version(sub, post_id, version_id),
    )
    .await
    .inspect(|_| info!(%post_id, %version_id, "post version restored"))
}

/// Fetches extended info for `post_id` (`GET /api/v4/posts/:postId/info`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn load_post_info(
    api: &ChatClient,
    sub: &Subdomain,
    post_id: Uuid,
) -> Result<Post, LoadError> {
    let result = call_api("get_post_info", api.get_post_info(sub, post_id)).await;
    if let Ok(ref post) = result {
        debug!(%post_id, edit_at = ?post.edit_at, "post info loaded");
    }
    result
}
