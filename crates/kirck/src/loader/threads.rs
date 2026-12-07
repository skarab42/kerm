//! Asynchronous kChat API loaders for thread reading, replying, and read receipts.

use std::collections::HashSet;

use kchat_api::{
    KchatClient, Subdomain,
    models::{
        post::{CreatePostRequest, Post, PostList},
        user::User,
    },
};
use tracing::info;
use uuid::Uuid;

use super::{LoadError, log_and_format_error};
use crate::state::POSTS_PAGE_SIZE;

/// Fetches a post and its thread replies and resolves any unknown reply authors.
pub(crate) async fn load_post_thread(
    api: &KchatClient,
    subdomain: &Subdomain,
    post_id: Uuid,
    known_users: &HashSet<Uuid>,
) -> Result<(PostList, Vec<User>), LoadError> {
    let post_list = api
        .get_post_thread(subdomain, post_id, Some(POSTS_PAGE_SIZE))
        .await
        .map_err(|err| log_and_format_error("get_post_thread", &err))?;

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
        .map_err(|err| log_and_format_error("thread_authors_lookup", &err))?;

    info!(
        %post_id,
        posts = post_list.posts.len(),
        resolved_authors = users.len(),
        "thread posts loaded"
    );

    Ok((post_list, users))
}

/// Sends a reply inside a thread (`POST /api/v4/posts` with `root_id`).
pub(crate) async fn send_thread_reply(
    api: &KchatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    root_id: Uuid,
    message: String,
) -> Result<Post, LoadError> {
    let request = CreatePostRequest {
        channel_id,
        message,
        root_id: Some(root_id),
    };
    let post = api
        .create_post(subdomain, &request)
        .await
        .map_err(|err| log_and_format_error("create_thread_reply", &err))?;
    info!(%channel_id, %root_id, post_id = %post.id, "thread reply sent");
    Ok(post)
}

/// Marks a thread as read up to `timestamp_ms`.
pub(crate) async fn mark_thread_read(
    api: &KchatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    thread_id: Uuid,
    timestamp_ms: u64,
) -> Result<(), LoadError> {
    api.mark_thread_read(subdomain, team_id, thread_id, timestamp_ms)
        .await
        .map_err(|err| log_and_format_error("mark_thread_read", &err))?;
    info!(%team_id, %thread_id, timestamp_ms, "thread marked read");
    Ok(())
}
