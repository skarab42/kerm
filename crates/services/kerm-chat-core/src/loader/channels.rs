//! Asynchronous kChat API loaders for channel notification properties and category mute mutations.

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::channel::{
        ChannelCategory, ChannelStats, UpdateChannelCategoryRequest,
        UpdateChannelNotifyPropsRequest,
    },
};
use tracing::info;
use uuid::Uuid;

use super::{LoadError, log_and_format_error};

/// Updates per-channel notification properties (`mark_unread`, `desktop`, `push`,
/// `ignore_channel_mentions`, `channel_auto_follow_threads`) on the server.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn update_channel_notify_props(
    api: &ChatClient,
    subdomain: &Subdomain,
    request: &UpdateChannelNotifyPropsRequest,
) -> Result<(), LoadError> {
    api.update_channel_notify_props(subdomain, request)
        .await
        .map_err(|err| log_and_format_error("update_channel_notify_props", &err))?;
    let muted = request
        .mark_unread
        .is_some_and(|m| m == kerm_chat_api::ChannelMarkUnread::Mention);
    info!(
        channel_id = %request.channel_id,
        muted,
        desktop = request.desktop.map(kerm_chat_api::ChannelNotifyLevel::as_str),
        push = request.push.map(kerm_chat_api::ChannelNotifyLevel::as_str),
        "channel notify_props updated"
    );
    Ok(())
}

/// Updates a sidebar channel category (`collapsed` and/or `muted`) on the server.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn update_channel_category(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    category: &UpdateChannelCategoryRequest,
) -> Result<ChannelCategory, LoadError> {
    let updated = api
        .update_channel_category(subdomain, team_id, category)
        .await
        .map_err(|err| log_and_format_error("update_channel_category", &err))?;
    info!(
        category_id = %updated.id,
        collapsed = updated.collapsed,
        muted = updated.muted,
        "sidebar category updated"
    );
    Ok(updated)
}

/// Fetches per-channel statistics (including `member_count`) from the server.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn load_channel_stats(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
) -> Result<ChannelStats, LoadError> {
    let stats = api
        .get_channel_stats(subdomain, channel_id)
        .await
        .map_err(|err| log_and_format_error("load_channel_stats", &err))?;
    tracing::debug!(
        %channel_id,
        member_count = stats.member_count,
        "channel stats loaded"
    );
    Ok(stats)
}
