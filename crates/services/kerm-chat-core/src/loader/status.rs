//! Asynchronous kChat API loaders for user profiles and custom user statuses.

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::user::{CurrentUser, CustomStatus, User},
};
use tracing::info;
use uuid::Uuid;

use super::{LoadError, log_and_format_error};

/// Refreshes the authenticated user's profile (`GET /api/v4/users/me`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn refresh_me(api: &ChatClient, subdomain: &Subdomain) -> Result<CurrentUser, LoadError> {
    api.get_me(subdomain)
        .await
        .map_err(|e| log_and_format_error("refresh_me", &e))
}

/// Refreshes user profiles for the given user IDs (`POST /api/v4/users/ids`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn refresh_users(
    api: &ChatClient,
    subdomain: &Subdomain,
    user_ids: &[Uuid],
) -> Result<Vec<User>, LoadError> {
    let res = api.get_users_by_ids(subdomain, user_ids).await;
    res.map_err(|err| log_and_format_error("refresh_users", &err))
}

/// Sets the authenticated user's custom status (`PUT /api/v4/users/me/status/custom`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn set_my_custom_status(
    api: &ChatClient,
    subdomain: &Subdomain,
    status: &CustomStatus,
) -> Result<(), LoadError> {
    api.set_custom_status(subdomain, status)
        .await
        .map_err(|err| log_and_format_error("set_custom_status", &err))?;
    info!(emoji = %status.emoji, "custom status updated");
    Ok(())
}

/// Clears the authenticated user's custom status (`DELETE /api/v4/users/me/status/custom`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn clear_my_custom_status(
    api: &ChatClient,
    subdomain: &Subdomain,
) -> Result<(), LoadError> {
    api.clear_custom_status(subdomain)
        .await
        .map_err(|err| log_and_format_error("clear_custom_status", &err))?;
    info!("custom status cleared");
    Ok(())
}
