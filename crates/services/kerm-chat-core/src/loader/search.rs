//! Asynchronous loaders for global post/file search and saved/flagged posts.

use std::{collections::HashSet, hash::BuildHasher};

use kerm_chat_api::{
    ChatClient, FileSearchResults, PostSearchResults, SearchOptions, Subdomain,
    models::{post::PostList, user::User},
};
use tracing::{debug, warn};
use uuid::Uuid;

use super::{
    LoadError, collect_missing_author_ids_from_posts, log_and_format_error,
    resolve_missing_authors, resolve_missing_user_ids,
};

/// Default page size requested for global workspace post and file search queries.
pub const SEARCH_PAGE_SIZE: u16 = 20;

/// Page size used for flagged/saved posts (both bootstrap and modal load).
const FLAGGED_PAGE_SIZE: u16 = 200;

/// Paginated query options for [`load_search_posts`] and [`load_search_files`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchQueryParams<'a> {
    /// Search query string (including optional kChat operators).
    pub terms: &'a str,
    /// Zero-based page index.
    pub page: u32,
    /// Maximum number of results to request (`1..=200`).
    pub per_page: u16,
    /// Whether to combine terms with OR instead of AND.
    pub is_or_search: bool,
    /// Optional client timezone offset in seconds from UTC (used by post and file date operators).
    pub time_zone_offset: Option<i32>,
}

impl<'a> SearchQueryParams<'a> {
    /// Creates default first-page AND search parameters using [`SEARCH_PAGE_SIZE`].
    #[must_use]
    pub const fn new(terms: &'a str) -> Self {
        Self {
            terms,
            page: 0,
            per_page: SEARCH_PAGE_SIZE,
            is_or_search: false,
            time_zone_offset: None,
        }
    }

    const fn into_api_options(self) -> SearchOptions {
        SearchOptions {
            page: self.page,
            per_page: self.per_page,
            is_or_search: self.is_or_search,
            time_zone_offset: self.time_zone_offset,
        }
    }
}

/// Searches posts across `team_id` and resolves any unknown authors.
///
/// # Errors
///
/// Returns [`LoadError`] if searching posts or resolving authors fails.
pub async fn load_search_posts<S: BuildHasher + Sync>(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    query: SearchQueryParams<'_>,
    known_users: &HashSet<Uuid, S>,
) -> Result<(PostSearchResults, Vec<User>), LoadError> {
    let results = api
        .search_posts(subdomain, team_id, query.terms, query.into_api_options())
        .await
        .map_err(|err| log_and_format_error("search_posts", &err))?;
    debug!(
        results = results.order.len(),
        has_limitation = results.has_limitation,
        page = query.page,
        "search posts loaded"
    );
    let missing_authors = collect_missing_author_ids_from_posts(&results.posts, known_users);
    let users =
        resolve_missing_user_ids(api, subdomain, &missing_authors, "search_posts_authors").await?;
    Ok((results, users))
}

/// Searches files across `team_id` and resolves any unknown uploader accounts.
///
/// # Errors
///
/// Returns [`LoadError`] if searching files or resolving uploaders fails.
pub async fn load_search_files<S: BuildHasher + Sync>(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    query: SearchQueryParams<'_>,
    known_users: &HashSet<Uuid, S>,
) -> Result<(FileSearchResults, Vec<User>), LoadError> {
    let results = api
        .search_files(subdomain, team_id, query.terms, query.into_api_options())
        .await
        .map_err(|err| log_and_format_error("search_files", &err))?;
    debug!(
        results = results.order.len(),
        has_limitation = results.has_limitation,
        page = query.page,
        "search files loaded"
    );
    let missing_uploaders: Vec<Uuid> = results
        .file_infos
        .values()
        .filter_map(|file| file.user_id)
        .filter(|id| !known_users.contains(id))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let users =
        resolve_missing_user_ids(api, subdomain, &missing_uploaders, "search_files_authors")
            .await?;
    Ok((results, users))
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
