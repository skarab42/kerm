//! Asynchronous kChat API loaders for channel notification properties, lifecycle mutations,
//! sidebar categories, and batch read-state mutations.

mod info;
mod lifecycle;

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::channel::{
        BatchUpdatedCategory, ChannelCategory, ChannelStats, CreateChannelCategoryRequest,
        UpdateChannelCategoryRequest, UpdateChannelNotifyPropsRequest, ViewChannelResponse,
    },
};
use tracing::info;
use uuid::Uuid;

pub use self::{
    info::{
        add_channel_member, cancel_pending_guest_invite, load_channel_info_snapshot,
        load_channel_members_page, remove_channel_member, set_channel_member_admin,
    },
    lifecycle::{
        BrowseChannelsQuery, archive_channel, browse_team_channels,
        convert_group_message_to_private_channel, create_channel, join_channel,
        list_deleted_team_channels, list_public_team_channels, patch_channel, restore_channel,
        search_channels, update_channel_privacy,
    },
};
use super::{LoadError, LoadErrorKind, LoadErrorReason, errors::call_api, log_and_format_error};
use crate::{
    messages::build_collapse_previews_pref,
    sidebar::{build_show_unread_section_pref, parse_show_unread_section_pref},
};

/// Returns `true` when `err` indicates that a mutation was rejected due to workspace plan quota
/// or insufficient permissions (`HTTP 403` / `HTTP 409`).
#[must_use]
pub const fn is_quota_or_forbidden_error(err: &LoadError) -> bool {
    matches!(err.kind, LoadErrorKind::Forbidden)
        || matches!(
            err.reason,
            LoadErrorReason::Forbidden(_) | LoadErrorReason::Conflict(_)
        )
}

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

/// Updates a sidebar channel category (`collapsed`, `muted`, `display_name`, `sorting`, and/or
/// `channel_ids`) on the server.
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

/// Creates a new custom sidebar channel category on the server.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn create_channel_category(
    api: &ChatClient,
    sub: &Subdomain,
    team_id: Uuid,
    req: &CreateChannelCategoryRequest,
) -> Result<ChannelCategory, LoadError> {
    api.create_channel_category(sub, team_id, req)
        .await
        .inspect(|cat| info!(%team_id, category_id = %cat.id, "sidebar category created"))
        .map_err(|err| log_and_format_error("create_channel_category", &err))
}

/// Batch-updates one or more sidebar channel categories on the server.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn update_channel_categories(
    api: &ChatClient,
    sub: &Subdomain,
    team_id: Uuid,
    cats: &[UpdateChannelCategoryRequest],
) -> Result<Vec<BatchUpdatedCategory>, LoadError> {
    if cats.is_empty() {
        return Ok(Vec::new());
    }
    let updated = call_api(
        "update_channel_categories",
        api.update_channel_categories(sub, team_id, cats),
    )
    .await?;
    info!(%team_id, count = updated.len(), "sidebar categories updated");
    Ok(updated)
}

/// Deletes a custom sidebar channel category on the server.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn delete_channel_category(
    api: &ChatClient,
    sub: &Subdomain,
    team_id: Uuid,
    id: &str,
) -> Result<(), LoadError> {
    let res = api.delete_channel_category(sub, team_id, id).await;
    res.map_err(|err| log_and_format_error("delete_channel_category", &err))?;
    info!(%team_id, category_id = id, "sidebar category deleted");
    Ok(())
}

/// Updates the sidebar category display order on the server.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn update_channel_category_order(
    api: &ChatClient,
    sub: &Subdomain,
    team_id: Uuid,
    order: &[String],
) -> Result<Vec<String>, LoadError> {
    match api.update_channel_category_order(sub, team_id, order).await {
        Ok(confirmed) => {
            tracing::debug!(%team_id, count = confirmed.len(), "sidebar category order updated");
            Ok(confirmed)
        }
        Err(err) => Err(log_and_format_error("update_channel_category_order", &err)),
    }
}

/// Marks multiple channels as read in a single batch API call.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn mark_channels_read(
    api: &ChatClient,
    sub: &Subdomain,
    ids: &[Uuid],
) -> Result<ViewChannelResponse, LoadError> {
    if ids.is_empty() {
        return Ok(ViewChannelResponse {
            status: "OK".to_owned(),
            last_viewed_at_times: std::collections::BTreeMap::new(),
        });
    }
    let resp = call_api("mark_channels_read", api.mark_channels_read(sub, ids)).await?;
    info!(count = ids.len(), status = %resp.status, "channels marked as read");
    Ok(resp)
}

/// Loads the user's `sidebar_settings / show_unread_section` preference from the server.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn load_show_unread_section(
    api: &ChatClient,
    sub: &Subdomain,
) -> Result<bool, LoadError> {
    let prefs = call_api("load_show_unread_section", api.list_my_preferences(sub)).await?;
    Ok(parse_show_unread_section_pref(&prefs))
}

async fn save_single_preference(
    api: &ChatClient,
    sub: &Subdomain,
    stage: &'static str,
    pref: kerm_chat_api::UserPreference,
) -> Result<(), LoadError> {
    call_api(stage, api.save_my_preferences(sub, &[pref])).await
}

/// Persists the user's `sidebar_settings / show_unread_section` preference on the server.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn set_show_unread_section(
    api: &ChatClient,
    sub: &Subdomain,
    user_id: Uuid,
    enabled: bool,
) -> Result<(), LoadError> {
    save_single_preference(
        api,
        sub,
        "set_show_unread_section",
        build_show_unread_section_pref(user_id, enabled),
    )
    .await
}

/// Persists the user's `display_settings / collapse_previews` preference on the server.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn set_collapse_previews(
    api: &ChatClient,
    sub: &Subdomain,
    user_id: Uuid,
    collapsed: bool,
) -> Result<(), LoadError> {
    let pref = build_collapse_previews_pref(user_id, collapsed);
    save_single_preference(api, sub, "set_collapse_previews", pref).await?;
    info!(collapsed, "collapse_previews preference updated");
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::is_quota_or_forbidden_error;
    use crate::loader::{LoadError, LoadErrorKind, LoadErrorReason};

    #[test]
    fn is_quota_or_forbidden_error_matches_forbidden_and_conflict() {
        assert!(is_quota_or_forbidden_error(&LoadError::new(
            LoadErrorKind::Forbidden,
            LoadErrorReason::Forbidden(None),
        )));
        assert!(is_quota_or_forbidden_error(&LoadError::other(
            LoadErrorReason::Forbidden(Some("quota".to_owned())),
        )));
        assert!(is_quota_or_forbidden_error(&LoadError::other(
            LoadErrorReason::Conflict(Some("limit reached".to_owned())),
        )));
        assert!(!is_quota_or_forbidden_error(&LoadError::unauthorized(
            LoadErrorReason::TokenExpired(None),
        )));
        assert!(!is_quota_or_forbidden_error(&LoadError::other(
            LoadErrorReason::Network,
        )));
        assert!(!is_quota_or_forbidden_error(&LoadError::other(
            LoadErrorReason::RateLimited,
        )));
    }
}
