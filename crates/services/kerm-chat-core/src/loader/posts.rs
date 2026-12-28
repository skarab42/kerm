//! Asynchronous kChat API loaders for channel posts, reactions, and read receipts.

mod ack;
mod forward;

use std::{collections::HashSet, hash::BuildHasher};

use kerm_chat_api::{
    ChannelPostsQuery, ChatClient, PostPageCursor, Subdomain,
    models::{
        post::{
            AddReactionRequest, CreatePostMetadata, CreatePostRequest, PatchPostRequest, Post,
            PostList, PostPriority, Reaction,
        },
        user::User,
    },
};
use tracing::info;
use uuid::Uuid;

pub use self::{
    ack::{acknowledge_post, unacknowledge_post},
    forward::{ForwardPostDestination, ForwardedPostOutcome, forward_post},
};
use super::{LoadError, errors::call_api, log_and_format_error, resolve_missing_authors};
use crate::{messages::normalize_scoped_priority, model::POSTS_PAGE_SIZE};

/// Fetches a page of posts for `channel_id` at `cursor` and resolves any unknown authors.
///
/// # Errors
///
/// Returns [`LoadError`] if fetching posts or resolving authors fails.
pub async fn load_channel_posts<S: BuildHasher + Sync>(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    cursor: PostPageCursor,
    known_users: &HashSet<Uuid, S>,
) -> Result<(PostList, Vec<User>), LoadError> {
    let query = ChannelPostsQuery {
        cursor,
        per_page: Some(POSTS_PAGE_SIZE),
    };
    let post_list = api
        .list_channel_posts(subdomain, channel_id, &query)
        .await
        .map_err(|err| log_and_format_error("list_channel_posts", &err))?;

    let users = resolve_missing_authors(
        api,
        subdomain,
        &post_list,
        known_users,
        "post_authors_lookup",
    )
    .await?;

    info!(
        %channel_id,
        posts = post_list.order.len(),
        resolved_authors = users.len(),
        "channel posts loaded"
    );

    Ok((post_list, users))
}

/// Fetches IDs of posts deleted in `channel_id` since `since_ms` (Unix milliseconds)
/// (`GET /api/v4/channels/:channelId/deleted_posts?since=:sinceMs`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn load_deleted_posts(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    since_ms: u64,
) -> Result<Vec<Uuid>, LoadError> {
    let ids = call_api(
        "list_deleted_posts",
        api.list_deleted_posts(subdomain, channel_id, since_ms),
    )
    .await?;
    if !ids.is_empty() {
        info!(
            %channel_id,
            since_ms,
            deleted = ids.len(),
            "deleted channel posts fetched"
        );
    }
    Ok(ids)
}

/// Fetches a single post by ID (`GET /api/v4/posts/:postId`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn get_post(
    api: &ChatClient,
    subdomain: &Subdomain,
    post_id: Uuid,
) -> Result<Post, LoadError> {
    call_api("get_post", api.get_post(subdomain, post_id)).await
}

/// Sends a new chat message (`POST /api/v4/posts`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn send_post(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    message: String,
    priority: Option<PostPriority>,
) -> Result<Post, LoadError> {
    let request = CreatePostRequest {
        channel_id,
        message,
        root_id: None,
        file_ids: Vec::new(),
        metadata: normalize_scoped_priority(None, priority)
            .map(|priority| CreatePostMetadata { priority }),
    };
    let post = api
        .create_post(subdomain, &request)
        .await
        .map_err(|err| log_and_format_error("create_post", &err))?;
    info!(%channel_id, post_id = %post.id, "post sent");
    Ok(post)
}

/// Updates an existing post's message body (`PUT /api/v4/posts/:postId/patch`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn edit_post(
    api: &ChatClient,
    subdomain: &Subdomain,
    post_id: Uuid,
    message: String,
) -> Result<Post, LoadError> {
    let request = PatchPostRequest { message };
    let post = api
        .patch_post(subdomain, post_id, &request)
        .await
        .map_err(|err| log_and_format_error("edit_post", &err))?;
    info!(%post_id, "post updated");
    Ok(post)
}

/// Permanently deletes a post (`DELETE /api/v4/posts/:postId`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn delete_post(
    api: &ChatClient,
    subdomain: &Subdomain,
    post_id: Uuid,
) -> Result<(), LoadError> {
    api.delete_post(subdomain, post_id)
        .await
        .map_err(|err| log_and_format_error("delete_post", &err))?;
    info!(%post_id, "post deleted");
    Ok(())
}

/// Adds an emoji reaction to a post (`POST /api/v4/reactions`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn add_reaction(
    api: &ChatClient,
    subdomain: &Subdomain,
    user_id: Uuid,
    post_id: Uuid,
    emoji_name: String,
) -> Result<Reaction, LoadError> {
    let request = AddReactionRequest {
        user_id,
        post_id,
        emoji_name,
    };
    let reaction = api
        .add_reaction(subdomain, &request)
        .await
        .map_err(|err| log_and_format_error("add_reaction", &err))?;
    info!(%post_id, emoji = %reaction.emoji_name, "reaction added");
    Ok(reaction)
}

/// Removes the authenticated user's emoji reaction from a post
/// (`DELETE /api/v4/users/me/posts/:postId/reactions/:emojiName`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn remove_reaction(
    api: &ChatClient,
    subdomain: &Subdomain,
    post_id: Uuid,
    emoji_name: &str,
) -> Result<(), LoadError> {
    api.remove_reaction(subdomain, post_id, emoji_name)
        .await
        .map_err(|err| log_and_format_error("remove_reaction", &err))?;
    info!(%post_id, emoji = emoji_name, "reaction removed");
    Ok(())
}

/// Sends a read receipt (`POST /api/v4/channels/members/me/view`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn mark_channel_viewed(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
) -> Result<(), LoadError> {
    api.view_channel(subdomain, channel_id, None)
        .await
        .map_err(|err| log_and_format_error("view_channel", &err))?;
    info!(%channel_id, "channel marked viewed");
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
    subdomain: &Subdomain,
    user_id: Uuid,
    post_id: Uuid,
) -> Result<(), LoadError> {
    call_api(
        "mark_post_unread",
        api.mark_post_unread(subdomain, user_id, post_id),
    )
    .await
    .map(|()| info!(%post_id, "post marked unread"))
}

async fn set_post_pinned(
    api: &ChatClient,
    subdomain: &Subdomain,
    post_id: Uuid,
    pinned: bool,
) -> Result<(), LoadError> {
    if pinned {
        call_api("pin_post", api.pin_post(subdomain, post_id)).await?;
        info!(%post_id, "post pinned");
    } else {
        call_api("unpin_post", api.unpin_post(subdomain, post_id)).await?;
        info!(%post_id, "post unpinned");
    }
    Ok(())
}

/// Pins `post_id` in its channel (`POST /api/v4/posts/:postId/pin`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn pin_post(api: &ChatClient, sub: &Subdomain, post_id: Uuid) -> Result<(), LoadError> {
    set_post_pinned(api, sub, post_id, true).await
}

/// Unpins `post_id` from its channel (`POST /api/v4/posts/:postId/unpin`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn unpin_post(api: &ChatClient, sub: &Subdomain, post_id: Uuid) -> Result<(), LoadError> {
    set_post_pinned(api, sub, post_id, false).await
}

/// Fetches pinned posts for `channel_id` (`GET /api/v4/channels/:channelId/pinned`)
/// and resolves any unknown authors.
///
/// # Errors
///
/// Returns [`LoadError`] if fetching pinned posts or resolving authors fails.
pub async fn load_pinned_posts<S: BuildHasher + Sync>(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    known_users: &HashSet<Uuid, S>,
) -> Result<(PostList, Vec<User>), LoadError> {
    let post_list = call_api(
        "list_pinned_posts",
        api.list_pinned_posts(subdomain, channel_id),
    )
    .await?;

    let users = resolve_missing_authors(
        api,
        subdomain,
        &post_list,
        known_users,
        "pinned_posts_authors",
    )
    .await?;

    info!(
        %channel_id,
        posts = post_list.order.len(),
        resolved_authors = users.len(),
        "pinned posts loaded"
    );

    Ok((post_list, users))
}
