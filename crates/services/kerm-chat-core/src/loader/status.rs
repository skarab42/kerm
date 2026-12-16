//! Asynchronous kChat API loaders for custom user statuses.

use kerm_chat_api::{ChatClient, Subdomain, models::user::CustomStatus};
use tracing::info;

use super::{LoadError, log_and_format_error};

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
