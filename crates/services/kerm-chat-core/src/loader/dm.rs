//! Asynchronous kChat API loaders for team user listing, user search, and DM channel creation.

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::{channel::Channel, user::User},
};
use tracing::{debug, info};
use uuid::Uuid;

use super::{LoadError, errors::call_api};

/// Maximum number of team users fetched in a single DM picker listing request.
pub const TEAM_USERS_PER_PAGE: u32 = 200;

/// Fetches the first page of users belonging to `team_id` (`GET /api/v4/users`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn list_team_users(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
) -> Result<Vec<User>, LoadError> {
    let users = call_api(
        "list_team_users",
        api.list_team_users(subdomain, team_id, 0, TEAM_USERS_PER_PAGE),
    )
    .await?;
    debug!(%team_id, count = users.len(), "team users loaded");
    Ok(users)
}

/// Searches workspace users matching `term` (`POST /api/v4/users/search`).
///
/// Returns an empty list without issuing a network request when `term` is blank.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn search_users(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    term: &str,
) -> Result<Vec<User>, LoadError> {
    let trimmed = term.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    call_api(
        "search_users",
        api.search_users(subdomain, team_id, trimmed),
    )
    .await
}

/// Creates or fetches the 1-on-1 direct message channel between `my_user_id` and `target_user_id`
/// (`POST /api/v4/channels/direct`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn create_direct_channel(
    api: &ChatClient,
    subdomain: &Subdomain,
    my_user_id: Uuid,
    target_user_id: Uuid,
) -> Result<Channel, LoadError> {
    let channel = call_api(
        "create_direct_channel",
        api.create_direct_channel(subdomain, my_user_id, target_user_id),
    )
    .await?;
    info!(channel_id = %channel.id, %target_user_id, "direct channel ready");
    Ok(channel)
}
