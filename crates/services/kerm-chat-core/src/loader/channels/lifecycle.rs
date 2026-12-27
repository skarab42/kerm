//! Asynchronous kChat API loaders for channel lifecycle operations (create, browse/search,
//! join, patch, archive, restore, and privacy conversion).

#[cfg(test)]
mod tests;

use std::collections::HashSet;

use kerm_chat_api::{
    ApiError, ChatClient, ConvertGroupMessageRequest, CreateChannelRequest, PatchChannelRequest,
    SearchChannelsRequest, Subdomain,
    models::channel::{Channel, ChannelMember, ChannelType},
};
use tracing::{debug, info};
use uuid::Uuid;

use super::super::{LoadError, errors::call_api, log_and_format_error};
use crate::channel_lifecycle::BrowseChannelFilter;

async fn run_channel_op<T>(
    stage: &'static str,
    channel_id: Uuid,
    fut: impl Future<Output = Result<T, ApiError>>,
) -> Result<T, LoadError> {
    let outcome = call_api(stage, fut).await?;
    info!(%channel_id, stage, "channel lifecycle operation completed");
    Ok(outcome)
}

/// Creates a new public or private channel in a team (`POST /api/v4/channels`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn create_channel(
    api: &ChatClient,
    subdomain: &Subdomain,
    request: &CreateChannelRequest,
) -> Result<Channel, LoadError> {
    let response = api.create_channel(subdomain, request).await;
    if let Ok(ref channel) = response {
        info!(
            channel_id = %channel.id,
            team_id = %request.team_id,
            kind = ?channel.kind,
            slug = %channel.name,
            "channel created"
        );
    }
    response.map_err(|err| log_and_format_error("create_channel", &err))
}

/// Lists paginated public channels in `team_id` (`GET /api/v4/teams/:teamId/channels`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn list_public_team_channels(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    page: u32,
    per_page: u32,
) -> Result<Vec<Channel>, LoadError> {
    let fut = api.list_public_team_channels(subdomain, team_id, page, per_page);
    call_api("list_public_team_channels", fut).await.inspect(
        |list| debug!(%team_id, page, per_page, count = list.len(), "team channels loaded"),
    )
}

/// Lists paginated archived (soft-deleted) channels in `team_id`
/// (`GET /api/v4/teams/:teamId/channels/deleted`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn list_deleted_team_channels(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    page: u32,
    per_page: u32,
) -> Result<Vec<Channel>, LoadError> {
    let channels = call_api(
        "list_deleted_team_channels",
        api.list_deleted_team_channels(subdomain, team_id, page, per_page),
    )
    .await?;
    debug!(
        %team_id,
        page,
        per_page,
        count = channels.len(),
        "archived team channels loaded"
    );
    Ok(channels)
}

/// Parameters for [`browse_team_channels`].
#[derive(Debug, Clone, Copy)]
pub struct BrowseChannelsQuery<'a> {
    /// Workspace team UUID.
    pub team_id: Uuid,
    /// Channel filter mode (`All`, `Public`, `Private`, or `Archived`).
    pub filter: BrowseChannelFilter,
    /// Search query string (blank/whitespace lists channels without calling `/channels/search`).
    pub query: &'a str,
    /// Zero-based page index for paginated endpoints.
    pub page: u32,
    /// Maximum number of channels per page (`1..=200`).
    pub per_page: u32,
}

/// Fetches channels for `/browse` and Quick Switcher discovery without hitting
/// `POST /api/v4/channels/search` on blank queries (which live kChat rejects with HTTP `422`).
///
/// - Non-empty `params.query`: calls `POST /api/v4/channels/search` with
///   [`BrowseChannelFilter::to_search_request`].
/// - Empty/whitespace `params.query`:
///   - [`BrowseChannelFilter::Public`]: `GET /api/v4/teams/:teamId/channels`.
///   - [`BrowseChannelFilter::Private`]: `GET /api/v4/users/me/teams/:teamId/channels`, filtered
///     to active private channels.
///   - [`BrowseChannelFilter::All`]: merges and deduplicates public team channels with the
///     caller's active public/private team channels.
///   - [`BrowseChannelFilter::Archived`]: `GET /api/v4/teams/:teamId/channels/deleted`.
///
/// # Errors
///
/// Returns [`LoadError`] if any underlying kChat API request fails.
pub async fn browse_team_channels(
    api: &ChatClient,
    subdomain: &Subdomain,
    params: BrowseChannelsQuery<'_>,
) -> Result<Vec<Channel>, LoadError> {
    if !params.query.trim().is_empty() {
        let req = params.filter.to_search_request(
            params.team_id,
            params.query,
            params.page,
            params.per_page,
        );
        return search_channels(api, subdomain, &req).await;
    }

    browse_empty_query(api, subdomain, params).await
}

async fn browse_empty_query(
    api: &ChatClient,
    subdomain: &Subdomain,
    params: BrowseChannelsQuery<'_>,
) -> Result<Vec<Channel>, LoadError> {
    match params.filter {
        BrowseChannelFilter::Public => {
            list_public_team_channels(api, subdomain, params.team_id, params.page, params.per_page)
                .await
        }
        BrowseChannelFilter::Private => Ok(call_api(
            "list_team_channels",
            api.list_team_channels(subdomain, params.team_id),
        )
        .await?
        .into_iter()
        .filter(|ch| !ch.is_archived() && ch.kind == ChannelType::Private)
        .collect()),
        BrowseChannelFilter::All => {
            let (public_channels, member_channels) = tokio::try_join!(
                list_public_team_channels(
                    api,
                    subdomain,
                    params.team_id,
                    params.page,
                    params.per_page,
                ),
                call_api(
                    "list_team_channels",
                    api.list_team_channels(subdomain, params.team_id),
                ),
            )?;
            Ok(merge_active_public_and_private(
                public_channels,
                member_channels,
            ))
        }
        BrowseChannelFilter::Archived => {
            list_deleted_team_channels(api, subdomain, params.team_id, params.page, params.per_page)
                .await
        }
    }
}

fn merge_active_public_and_private(
    public_channels: Vec<Channel>,
    member_channels: Vec<Channel>,
) -> Vec<Channel> {
    let mut seen = HashSet::with_capacity(public_channels.len() + member_channels.len());
    public_channels
        .into_iter()
        .chain(member_channels)
        .filter(|ch| {
            !ch.is_archived()
                && matches!(ch.kind, ChannelType::Public | ChannelType::Private)
                && seen.insert(ch.id)
        })
        .collect()
}

/// Searches channels across teams (`POST /api/v4/channels/search`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn search_channels(
    api: &ChatClient,
    subdomain: &Subdomain,
    request: &SearchChannelsRequest,
) -> Result<Vec<Channel>, LoadError> {
    call_api("search_channels", api.search_channels(subdomain, request))
        .await
        .inspect(|list| debug!(count = list.len(), "channel search completed"))
}

/// Joins `user_id` into `channel_id` (`POST /api/v4/channels/:channelId/members`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn join_channel(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<ChannelMember, LoadError> {
    let member = run_channel_op(
        "join_channel",
        channel_id,
        api.join_channel(subdomain, channel_id, user_id),
    )
    .await?;
    debug!(%channel_id, %user_id, "channel membership recorded");
    Ok(member)
}

/// Partially updates a channel's metadata (`PUT /api/v4/channels/:channelId/patch`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn patch_channel(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    request: &PatchChannelRequest,
) -> Result<Channel, LoadError> {
    let fut = api.patch_channel(subdomain, channel_id, request);
    call_api("patch_channel", fut)
        .await
        .inspect(|ch| info!(%channel_id, name = %ch.name, "channel patched"))
}

/// Archives (soft-deletes) `channel_id` (`DELETE /api/v4/channels/:channelId`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn archive_channel(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
) -> Result<(), LoadError> {
    if let Err(err) = api.archive_channel(subdomain, channel_id).await {
        return Err(log_and_format_error("archive_channel", &err));
    }
    info!(%channel_id, "channel archived");
    Ok(())
}

/// Restores an archived channel (`POST /api/v4/channels/:channelId/restore`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn restore_channel(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
) -> Result<Channel, LoadError> {
    run_channel_op(
        "restore_channel",
        channel_id,
        api.restore_channel(subdomain, channel_id),
    )
    .await
}

/// Converts a channel between public and private (`PUT /api/v4/channels/:channelId/privacy`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn update_channel_privacy(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    privacy: ChannelType,
) -> Result<Channel, LoadError> {
    let fut = api.update_channel_privacy(subdomain, channel_id, privacy);
    run_channel_op("update_channel_privacy", channel_id, fut).await
}

/// Converts a group message channel into a private channel
/// (`POST /api/v4/channels/:channelId/convert_to_channel?team_id=:teamId`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn convert_group_message_to_private_channel(
    api: &ChatClient,
    sub: &Subdomain,
    req: &ConvertGroupMessageRequest,
) -> Result<Channel, LoadError> {
    call_api(
        "convert_group_message_to_private_channel",
        api.convert_group_message_to_private_channel(sub, req),
    )
    .await
    .inspect(|ch| {
        info!(
            channel_id = %ch.id,
            team_id = %req.team_id,
            slug = %ch.name,
            "group message converted to private channel"
        );
    })
}
