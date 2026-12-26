//! Asynchronous kChat API loaders for thread reading, listing, replying, and mutations.

use std::{collections::HashSet, hash::BuildHasher};

use kerm_chat_api::{
    ChatClient, Subdomain, ThreadListQuery, ThreadPostsQuery,
    models::{
        post::{CreatePostRequest, Post, PostList},
        thread::UserThreadsResponse,
        user::User,
    },
};
use tracing::{info, warn};
use uuid::Uuid;

use super::{LoadError, log_and_format_error, resolve_missing_authors};
use crate::model::POSTS_PAGE_SIZE;

/// Workspace-wide unread followed-thread totals returned by kChat CRT endpoints.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnreadThreadsTotals {
    /// Count of followed threads with unread replies.
    pub unread_threads: u64,
    /// Count of unread mentions across followed threads.
    pub unread_mentions: u64,
}

/// Fetches a post and its thread replies (optionally paginated upward from `from_post`)
/// and resolves any unknown reply authors.
///
/// # Errors
///
/// Returns [`LoadError`] if fetching the thread or resolving authors fails.
pub async fn load_post_thread<S: BuildHasher + Sync>(
    api: &ChatClient,
    subdomain: &Subdomain,
    post_id: Uuid,
    from_post: Option<Uuid>,
    known_users: &HashSet<Uuid, S>,
) -> Result<(PostList, Vec<User>), LoadError> {
    let query = ThreadPostsQuery {
        from_post,
        per_page: Some(POSTS_PAGE_SIZE),
        direction: Some("up"),
    };
    let post_list = api
        .get_post_thread(subdomain, post_id, &query)
        .await
        .map_err(|err| log_and_format_error("get_post_thread", &err))?;

    let users = resolve_missing_authors(
        api,
        subdomain,
        &post_list,
        known_users,
        "thread_authors_lookup",
    )
    .await?;

    info!(
        %post_id,
        ?from_post,
        posts = post_list.posts.len(),
        resolved_authors = users.len(),
        "thread posts loaded"
    );

    Ok((post_list, users))
}

/// Fetches workspace-wide unread followed-thread totals; degrades gracefully to zeros on error.
pub async fn load_unread_threads_totals(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
) -> UnreadThreadsTotals {
    let query = ThreadListQuery::unread().per_page(1);
    match api.list_threads(subdomain, team_id, &query).await {
        Ok(resp) => UnreadThreadsTotals {
            unread_threads: resp.total_unread_threads,
            unread_mentions: resp.total_unread_mentions,
        },
        Err(err) => {
            warn!(
                %team_id,
                error = ?err,
                "failed to list unread threads; continuing with zero unread thread counts"
            );
            UnreadThreadsTotals::default()
        }
    }
}

/// Fetches a page of followed threads (`All` or `Unread`) and resolves missing root-post authors.
///
/// # Errors
///
/// Returns [`LoadError`] if listing threads or resolving authors fails.
pub async fn load_threads_list<S: BuildHasher + Sync>(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    query: &ThreadListQuery,
    known_users: &HashSet<Uuid, S>,
) -> Result<(UserThreadsResponse, Vec<User>), LoadError> {
    let resp = api
        .list_threads(subdomain, team_id, query)
        .await
        .map_err(|err| log_and_format_error("list_threads", &err))?;

    let missing_authors: Vec<Uuid> = resp
        .threads
        .iter()
        .map(|t| t.post.user_id)
        .filter(|id| !known_users.contains(id))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let users = api
        .get_users_by_ids(subdomain, &missing_authors)
        .await
        .map_err(|err| log_and_format_error("threads_list_authors_lookup", &err))?;

    info!(
        %team_id,
        unread_only = query.unread,
        before = ?query.before,
        count = resp.threads.len(),
        resolved_authors = users.len(),
        "threads list page loaded"
    );
    Ok((resp, users))
}

/// Sends a reply inside a thread (`POST /api/v4/posts` with `root_id`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn send_thread_reply(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    root_id: Uuid,
    message: String,
) -> Result<Post, LoadError> {
    let request = CreatePostRequest {
        channel_id,
        message,
        root_id: Some(root_id),
        file_ids: Vec::new(),
        metadata: None,
    };
    let post = api
        .create_post(subdomain, &request)
        .await
        .map_err(|err| log_and_format_error("create_thread_reply", &err))?;
    info!(%channel_id, %root_id, post_id = %post.id, "thread reply sent");
    Ok(post)
}

/// Marks a thread as read up to `timestamp_ms`.
pub(super) async fn mark_thread_read(
    api: &ChatClient,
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

/// Thread state mutation dispatched via [`apply_thread_mutation`].
#[derive(Debug)]
pub enum ThreadMutation {
    /// Mark a single thread read up to `timestamp_ms`.
    MarkRead {
        /// Target thread root post ID.
        thread_id: Uuid,
        /// Read cursor timestamp in Unix milliseconds.
        timestamp_ms: u64,
    },
    /// Mark all followed threads read.
    MarkAllRead,
    /// Mark a thread unread starting from `post_id`.
    MarkUnread {
        /// Target thread root post ID.
        thread_id: Uuid,
        /// Post ID to mark as first unread.
        post_id: Uuid,
    },
    /// Follow or unfollow a thread.
    SetFollowing {
        /// Target thread root post ID.
        thread_id: Uuid,
        /// Whether to follow (`true`) or unfollow (`false`).
        following: bool,
    },
}

/// Applies a thread read/unread/following mutation against kChat REST endpoints.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API mutation fails.
pub async fn apply_thread_mutation(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    mutation: ThreadMutation,
) -> Result<(), LoadError> {
    if let ThreadMutation::MarkRead {
        thread_id,
        timestamp_ms,
    } = mutation
    {
        return mark_thread_read(api, subdomain, team_id, thread_id, timestamp_ms).await;
    }
    let (stage, result) = match mutation {
        ThreadMutation::MarkAllRead => (
            "mark_all_threads_read",
            api.mark_all_threads_read(subdomain, team_id).await,
        ),
        ThreadMutation::MarkUnread { thread_id, post_id } => (
            "mark_thread_unread",
            api.mark_thread_unread(subdomain, team_id, thread_id, post_id)
                .await,
        ),
        ThreadMutation::SetFollowing {
            thread_id,
            following,
        } => (
            "set_thread_following",
            api.set_thread_following(subdomain, team_id, thread_id, following)
                .await,
        ),
        ThreadMutation::MarkRead { .. } => return Ok(()),
    };
    result.map_err(|err| log_and_format_error(stage, &err))?;
    info!(%team_id, stage, "thread mutation applied");
    Ok(())
}
