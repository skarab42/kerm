//! Asynchronous kChat API loaders for the Channel Info & Members panel.

#[cfg(test)]
mod tests;

use std::{
    collections::{HashMap, HashSet},
    hash::BuildHasher,
};

use kerm_chat_api::{
    ApiError, ChatClient, Subdomain,
    models::{
        channel::{
            ChannelGroup, ChannelMember, ChannelStats, ChannelType, PendingGuestInvite,
            UpdateSchemeRolesRequest,
        },
        user::User,
    },
};
use tracing::{debug, info};
use uuid::Uuid;

use super::super::{LoadError, errors::call_api, log_and_format_error};
use crate::channel_info::{CHANNEL_MEMBERS_PAGE_SIZE, ChannelInfoSnapshot, ChannelMemberEntry};

/// Maximum user IDs per `POST /api/v4/users/ids` batch.
const USER_IDS_BATCH_SIZE: usize = 200;

/// Loads the initial [`ChannelInfoSnapshot`] for `channel_id`.
///
/// Fetches channel stats and the first page of members in parallel (propagating errors), and
/// for [`ChannelType::Public`] / [`ChannelType::Private`] channels also fetches linked groups,
/// guest members, and (when `!viewer_is_guest`) pending guest invitations. Optional endpoints
/// that return HTTP `403` or `404` degrade gracefully to empty lists with a `debug!` log.
///
/// # Errors
///
/// Returns [`LoadError`] if loading core stats, members, user profiles, or a non-403/404
/// optional endpoint fails.
pub async fn load_channel_info_snapshot(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    channel_kind: ChannelType,
    viewer_is_guest: bool,
) -> Result<ChannelInfoSnapshot, LoadError> {
    let ((stats, raw_members), (groups, guest_users, pending_guests)) = tokio::try_join!(
        fetch_core_channel_info(api, subdomain, channel_id),
        fetch_channel_info_extras(api, subdomain, channel_id, channel_kind, viewer_is_guest),
    )?;

    let members_has_more = raw_members.len() >= usize::from(CHANNEL_MEMBERS_PAGE_SIZE);
    let guest_ids: HashSet<Uuid> = guest_users.iter().map(|u| u.id).collect();
    let seed_users: HashMap<Uuid, User> = guest_users.into_iter().map(|u| (u.id, u)).collect();
    let members =
        hydrate_member_entries(api, subdomain, raw_members, &guest_ids, seed_users).await?;

    debug!(
        %channel_id,
        members = members.len(),
        groups = groups.len(),
        pending_guests = pending_guests.len(),
        members_has_more,
        "channel info snapshot loaded"
    );

    Ok(ChannelInfoSnapshot {
        channel_id,
        stats,
        members,
        guest_ids,
        members_page: 0,
        members_has_more,
        groups,
        pending_guests,
    })
}

async fn fetch_core_channel_info(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
) -> Result<(ChannelStats, Vec<ChannelMember>), LoadError> {
    tokio::try_join!(
        call_api(
            "load_channel_info_stats",
            api.get_channel_stats(subdomain, channel_id),
        ),
        call_api(
            "load_channel_info_members",
            api.get_channel_members(subdomain, channel_id, 0, CHANNEL_MEMBERS_PAGE_SIZE),
        ),
    )
}

async fn fetch_channel_info_extras(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    channel_kind: ChannelType,
    viewer_is_guest: bool,
) -> Result<(Vec<ChannelGroup>, Vec<User>, Vec<PendingGuestInvite>), LoadError> {
    if !matches!(channel_kind, ChannelType::Public | ChannelType::Private) {
        return Ok((Vec::new(), Vec::new(), Vec::new()));
    }
    tokio::try_join!(
        fetch_optional_vec(
            "list_channel_groups",
            channel_id,
            api.list_channel_groups(subdomain, channel_id),
        ),
        fetch_optional_vec(
            "list_channel_guests",
            channel_id,
            api.list_channel_guests(subdomain, channel_id),
        ),
        fetch_optional_pending_guests(api, subdomain, channel_id, viewer_is_guest),
    )
}

/// Loads a single paginated page of channel members and hydrates their [`User`] profiles.
///
/// Returns `(entries, has_more)`.
///
/// # Errors
///
/// Returns [`LoadError`] if fetching members or hydrating user profiles fails.
pub async fn load_channel_members_page<S: BuildHasher + Sync>(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    page: u32,
    guest_ids: &HashSet<Uuid, S>,
) -> Result<(Vec<ChannelMemberEntry>, bool), LoadError> {
    let raw_members = call_api(
        "load_channel_members_page",
        api.get_channel_members(subdomain, channel_id, page, CHANNEL_MEMBERS_PAGE_SIZE),
    )
    .await?;
    let has_more = raw_members.len() >= usize::from(CHANNEL_MEMBERS_PAGE_SIZE);
    let entries =
        hydrate_member_entries(api, subdomain, raw_members, guest_ids, HashMap::new()).await?;
    debug!(
        %channel_id,
        page,
        count = entries.len(),
        has_more,
        "channel members page loaded"
    );
    Ok((entries, has_more))
}

async fn run_member_op<T>(
    stage: &'static str,
    channel_id: Uuid,
    user_id: Uuid,
    fut: impl Future<Output = Result<T, ApiError>>,
) -> Result<T, LoadError> {
    let outcome = call_api(stage, fut).await?;
    info!(%channel_id, %user_id, stage, "channel member operation completed");
    Ok(outcome)
}

/// Adds `user_id` to `channel_id` (`POST /api/v4/channels/:channelId/members`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn add_channel_member(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<ChannelMember, LoadError> {
    super::join_channel(api, subdomain, channel_id, user_id).await
}

/// Removes `user_id` from `channel_id` (`DELETE /api/v4/channels/:channelId/members/:userId`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn remove_channel_member(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<(), LoadError> {
    run_member_op(
        "remove_channel_member",
        channel_id,
        user_id,
        api.remove_channel_member(subdomain, channel_id, user_id),
    )
    .await
}

/// Promotes or demotes `user_id`'s channel administrator scheme role
/// (`PUT /api/v4/channels/:channelId/members/:userId/schemeRoles`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn set_channel_member_admin(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    user_id: Uuid,
    is_admin: bool,
) -> Result<(), LoadError> {
    let request = UpdateSchemeRolesRequest {
        scheme_user: true,
        scheme_admin: is_admin,
    };
    let fut = api.update_channel_member_scheme_roles(subdomain, channel_id, user_id, &request);
    run_member_op("set_channel_member_admin", channel_id, user_id, fut).await
}

/// Cancels a pending external guest email invitation (`DELETE /api/v4/teams/invites/email`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn cancel_pending_guest_invite(
    api: &ChatClient,
    subdomain: &Subdomain,
    invite_id: &str,
) -> Result<(), LoadError> {
    let fut = api.cancel_pending_guest_invite(subdomain, invite_id);
    call_api("cancel_pending_guest_invite", fut)
        .await
        .inspect(|()| info!(invite_id, "pending guest invite cancelled"))
}

async fn fetch_optional_vec<T>(
    stage: &'static str,
    channel_id: Uuid,
    fut: impl Future<Output = Result<Vec<T>, ApiError>>,
) -> Result<Vec<T>, LoadError> {
    match fut.await {
        Ok(items) => Ok(items),
        Err(err @ (ApiError::Forbidden { .. } | ApiError::HttpStatus { status: 404, .. })) => {
            debug!(
                stage,
                %channel_id,
                error = ?err,
                "optional channel info endpoint unavailable or forbidden; degrading to empty list"
            );
            Ok(Vec::new())
        }
        Err(err) => Err(log_and_format_error(stage, &err)),
    }
}

async fn fetch_optional_pending_guests(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    viewer_is_guest: bool,
) -> Result<Vec<PendingGuestInvite>, LoadError> {
    if viewer_is_guest {
        return Ok(Vec::new());
    }
    fetch_optional_vec(
        "list_channel_pending_guests",
        channel_id,
        api.list_channel_pending_guests(subdomain, channel_id),
    )
    .await
}

async fn hydrate_member_entries<S: BuildHasher + Sync>(
    api: &ChatClient,
    subdomain: &Subdomain,
    raw_members: Vec<ChannelMember>,
    guest_ids: &HashSet<Uuid, S>,
    mut users_by_id: HashMap<Uuid, User>,
) -> Result<Vec<ChannelMemberEntry>, LoadError> {
    let missing_ids: Vec<Uuid> = raw_members
        .iter()
        .map(|m| m.user_id)
        .filter(|id| !users_by_id.contains_key(id))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    for chunk in missing_ids.chunks(USER_IDS_BATCH_SIZE) {
        let fetched = call_api(
            "hydrate_channel_members",
            api.get_users_by_ids(subdomain, chunk),
        )
        .await?;
        for user in fetched {
            users_by_id.insert(user.id, user);
        }
    }

    Ok(raw_members
        .into_iter()
        .map(|member| {
            let uid = member.user_id;
            let user = users_by_id.get(&uid).cloned();
            let is_listed_guest = guest_ids.contains(&uid);
            ChannelMemberEntry::from_parts(member, user, is_listed_guest)
        })
        .collect())
}
