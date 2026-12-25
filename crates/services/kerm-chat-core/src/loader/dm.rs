//! Asynchronous kChat API loaders for team user listing, user search, DM/GM channel creation,
//! GM search, and DM/GM sidebar visibility persistence.

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::{
        channel::Channel,
        user::{User, UserPreference},
    },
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

/// Creates or fetches a group message channel for `user_ids`
/// (`POST /api/v4/channels/group`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn create_group_channel(
    api: &ChatClient,
    sub: &Subdomain,
    user_ids: &[Uuid],
) -> Result<Channel, LoadError> {
    debug!(members = user_ids.len(), "creating group message channel");
    let channel = call_api(
        "create_group_channel",
        api.create_group_channel(sub, user_ids),
    )
    .await?;
    info!(channel_id = %channel.id, members = user_ids.len(), "group channel ready");
    Ok(channel)
}

/// Searches group message channels matching `term` (`POST /api/v4/channels/group/search`).
///
/// Returns an empty list without issuing a network request when `term` is blank.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn search_group_channels(
    api: &ChatClient,
    subdomain: &Subdomain,
    term: &str,
) -> Result<Vec<Channel>, LoadError> {
    let trimmed = term.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let channels = call_api(
        "search_group_channels",
        api.search_group_channels(subdomain, trimmed),
    )
    .await?;
    debug!(count = channels.len(), "group channel search completed");
    Ok(channels)
}

/// Persists a single DM/GM sidebar visibility preference (`PUT /api/v4/users/me/preferences`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn set_conversation_visibility(
    api: &ChatClient,
    subdomain: &Subdomain,
    pref: &UserPreference,
) -> Result<(), LoadError> {
    call_api(
        "set_conversation_visibility",
        api.save_my_preferences(subdomain, std::slice::from_ref(pref)),
    )
    .await?;
    debug!(
        category = %pref.category,
        name = %pref.name,
        value = %pref.value,
        "conversation visibility updated"
    );
    Ok(())
}
