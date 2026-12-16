//! Asynchronous loaders for global post search and saved/flagged posts.

use std::{collections::HashSet, hash::BuildHasher};

use kerm_chat_api::{
    ChatClient, SearchPostsPage, Subdomain,
    models::{post::PostList, user::User},
};
use tracing::{debug, warn};
use uuid::Uuid;

use super::{LoadError, log_and_format_error, resolve_missing_authors};

/// Page size requested for global workspace search queries.
const SEARCH_PAGE_SIZE: u16 = 50;

/// Page size used for flagged/saved posts (both bootstrap and modal load).
const FLAGGED_PAGE_SIZE: u16 = 200;

/// Searches posts across `team_id` and resolves any unknown authors.
///
/// # Errors
///
/// Returns [`LoadError`] if searching posts or resolving authors fails.
pub async fn load_search_posts<S: BuildHasher + Sync>(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    terms: &str,
    known_users: &HashSet<Uuid, S>,
) -> Result<(PostList, Vec<User>), LoadError> {
    let list = api
        .search_posts(
            subdomain,
            team_id,
            terms,
            SearchPostsPage {
                page: 0,
                per_page: SEARCH_PAGE_SIZE,
            },
        )
        .await
        .map_err(|err| log_and_format_error("search_posts", &err))?;
    debug!(
        results = list.order.len(),
        has_limitation = list.has_limitation,
        "search posts loaded"
    );
    let users =
        resolve_missing_authors(api, subdomain, &list, known_users, "search_posts_authors").await?;
    Ok((list, users))
}

/// Fetches the authenticated user's saved/flagged posts in `team_id` and resolves unknown authors.
///
/// # Errors
///
/// Returns [`LoadError`] if fetching flagged posts or resolving authors fails.
pub async fn load_flagged_posts<S: BuildHasher + Sync>(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    known_users: &HashSet<Uuid, S>,
) -> Result<(PostList, Vec<User>), LoadError> {
    let list = api
        .list_flagged_posts(subdomain, team_id, 0, FLAGGED_PAGE_SIZE)
        .await
        .map_err(|err| log_and_format_error("list_flagged_posts", &err))?;
    let users =
        resolve_missing_authors(api, subdomain, &list, known_users, "flagged_posts_authors")
            .await?;
    Ok((list, users))
}

/// Best-effort fetch of flagged post IDs during workspace bootstrap; degrades to empty on failure.
pub async fn load_flagged_post_ids(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
) -> HashSet<Uuid> {
    match api
        .list_flagged_posts(subdomain, team_id, 0, FLAGGED_PAGE_SIZE)
        .await
    {
        Ok(list) => list.posts.into_keys().collect(),
        Err(err) => {
            warn!(
                subdomain = %subdomain,
                %team_id,
                error = ?err,
                "failed to load flagged post IDs; continuing with empty bookmark set"
            );
            HashSet::new()
        }
    }
}

/// Flags or unflags `post_id` for `user_id`, logging any failure via `tracing::warn!`.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn set_post_flagged(
    api: &ChatClient,
    subdomain: &Subdomain,
    user_id: Uuid,
    post_id: Uuid,
    flagged: bool,
) -> Result<(), LoadError> {
    let result = if flagged {
        api.flag_post(subdomain, user_id, post_id).await
    } else {
        api.unflag_post(subdomain, user_id, post_id).await
    };
    result.map_err(|err| {
        warn!(
            subdomain = %subdomain,
            %post_id,
            flagged,
            error = ?err,
            "failed to update flagged post preference"
        );
        LoadError::from_api_error(&err, super::classify_api_error(&err))
    })
}
