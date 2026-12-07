//! Asynchronous kChat API loaders for channel posts, reactions, and read receipts.

use std::collections::HashSet;

use kerm_chat_api::{
    ChannelPostsQuery, ChatClient, Subdomain,
    models::{
        post::{AddReactionRequest, CreatePostRequest, PatchPostRequest, Post, PostList, Reaction},
        user::User,
    },
};
use tracing::info;
use uuid::Uuid;

use super::{LoadError, log_and_format_error};
use crate::state::POSTS_PAGE_SIZE;

/// Fetches a page of posts for `channel_id` (optionally strictly older than `before`)
/// and resolves any unknown authors.
pub(crate) async fn load_channel_posts(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    before: Option<Uuid>,
    known_users: &HashSet<Uuid>,
) -> Result<(PostList, Vec<User>), LoadError> {
    let query = ChannelPostsQuery {
        before,
        per_page: Some(POSTS_PAGE_SIZE),
    };
    let post_list = api
        .list_channel_posts(subdomain, channel_id, &query)
        .await
        .map_err(|err| log_and_format_error("list_channel_posts", &err))?;

    let missing_authors: Vec<Uuid> = post_list
        .posts
        .values()
        .map(|post| post.user_id)
        .filter(|id| !known_users.contains(id))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    let users = api
        .get_users_by_ids(subdomain, &missing_authors)
        .await
        .map_err(|err| log_and_format_error("post_authors_lookup", &err))?;

    info!(
        %channel_id,
        posts = post_list.order.len(),
        resolved_authors = users.len(),
        "channel posts loaded"
    );

    Ok((post_list, users))
}

/// Sends a new chat message (`POST /api/v4/posts`).
pub(crate) async fn send_post(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    message: String,
) -> Result<Post, LoadError> {
    let request = CreatePostRequest {
        channel_id,
        message,
        root_id: None,
        file_ids: Vec::new(),
    };
    let post = api
        .create_post(subdomain, &request)
        .await
        .map_err(|err| log_and_format_error("create_post", &err))?;
    info!(%channel_id, post_id = %post.id, "post sent");
    Ok(post)
}

/// Updates an existing post's message body (`PUT /api/v4/posts/:postId/patch`).
pub(crate) async fn edit_post(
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
pub(crate) async fn delete_post(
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
pub(crate) async fn add_reaction(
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
pub(crate) async fn remove_reaction(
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
pub(crate) async fn mark_channel_viewed(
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
