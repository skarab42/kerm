//! Asynchronous kChat API loaders for unit-result post actions (unread, pin, unpin, move thread).

use kerm_chat_api::{ChatClient, Subdomain};
use tracing::info;
use uuid::Uuid;

use super::super::{LoadError, errors::call_api};

enum PostAction {
    MarkUnread { user_id: Uuid },
    Pin,
    Unpin,
    MoveThread { target_channel_id: Uuid },
}

async fn run_post_action(
    api: &ChatClient,
    subdomain: &Subdomain,
    post_id: Uuid,
    action: PostAction,
) -> Result<(), LoadError> {
    match action {
        PostAction::MarkUnread { user_id } => {
            call_api(
                "mark_post_unread",
                api.mark_post_unread(subdomain, user_id, post_id),
            )
            .await?;
            info!(%post_id, "post marked unread");
        }
        PostAction::Pin => {
            call_api("pin_post", api.pin_post(subdomain, post_id)).await?;
            info!(%post_id, "post pinned");
        }
        PostAction::Unpin => {
            call_api("unpin_post", api.unpin_post(subdomain, post_id)).await?;
            info!(%post_id, "post unpinned");
        }
        PostAction::MoveThread { target_channel_id } => {
            call_api(
                "move_thread",
                api.move_thread(subdomain, post_id, target_channel_id),
            )
            .await?;
            info!(%post_id, %target_channel_id, "thread moved");
        }
    }
    Ok(())
}

/// Marks the channel containing `post_id` as unread starting from `post_id`
/// (`POST /api/v4/users/:userId/posts/:postId/set_unread`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn mark_post_unread(
    api: &ChatClient,
    sub: &Subdomain,
    user_id: Uuid,
    post_id: Uuid,
) -> Result<(), LoadError> {
    run_post_action(api, sub, post_id, PostAction::MarkUnread { user_id }).await
}

/// Pins `post_id` in its channel (`POST /api/v4/posts/:postId/pin`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn pin_post(api: &ChatClient, sub: &Subdomain, post_id: Uuid) -> Result<(), LoadError> {
    run_post_action(api, sub, post_id, PostAction::Pin).await
}

/// Unpins `post_id` from its channel (`POST /api/v4/posts/:postId/unpin`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn unpin_post(api: &ChatClient, sub: &Subdomain, post_id: Uuid) -> Result<(), LoadError> {
    run_post_action(api, sub, post_id, PostAction::Unpin).await
}

/// Moves the thread containing `post_id` into `target_channel_id`
/// (`POST /api/v4/posts/:postId/move`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn move_thread(
    api: &ChatClient,
    sub: &Subdomain,
    post_id: Uuid,
    target_channel_id: Uuid,
) -> Result<(), LoadError> {
    run_post_action(
        api,
        sub,
        post_id,
        PostAction::MoveThread { target_channel_id },
    )
    .await
}
