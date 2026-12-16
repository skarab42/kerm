//! Asynchronous kChat API loaders for channel and category mute mutations.

use kerm_chat_api::{
    ChannelMarkUnread, ChatClient, Subdomain,
    models::channel::{
        ChannelCategory, UpdateChannelCategoryRequest, UpdateChannelNotifyPropsRequest,
    },
};
use tracing::info;
use uuid::Uuid;

use super::{LoadError, log_and_format_error};

/// Updates a channel's `notify_props.mark_unread` flag (`"mention"` = muted, `"all"` = unmuted).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn update_channel_mute(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    user_id: Uuid,
    muted: bool,
) -> Result<(), LoadError> {
    let mark_unread = if muted {
        ChannelMarkUnread::Mention
    } else {
        ChannelMarkUnread::All
    };
    let request = UpdateChannelNotifyPropsRequest {
        channel_id,
        user_id,
        mark_unread,
    };
    api.update_channel_notify_props(subdomain, &request)
        .await
        .map_err(|err| log_and_format_error("update_channel_notify_props", &err))?;
    info!(%channel_id, muted, "channel mute state updated");
    Ok(())
}

/// Updates a custom sidebar category's mute state on the server.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn update_category_mute(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    category: &UpdateChannelCategoryRequest,
) -> Result<ChannelCategory, LoadError> {
    let updated = api
        .update_channel_category(subdomain, team_id, category)
        .await
        .map_err(|err| log_and_format_error("update_channel_category", &err))?;
    info!(category_id = %updated.id, muted = updated.muted, "category mute state updated");
    Ok(updated)
}
