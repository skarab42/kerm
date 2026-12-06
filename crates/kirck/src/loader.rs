//! Asynchronous kChat API data loaders for M3.1 read-only view.

use std::collections::{HashMap, HashSet};

use kchat_api::{
    ChannelPostsQuery, KchatClient, Subdomain,
    models::{
        channel::{Channel, ChannelMember, ChannelType},
        post::{CreatePostRequest, Post, PostList},
        server::Server,
        user::{PresenceState, User},
    },
};
use rust_i18n::t;
use tracing::{error, info};
use uuid::Uuid;

use crate::{action::WorkspaceSnapshot, state::dm_peer_id};

/// Initial page size when opening a channel.
const INITIAL_POSTS_PER_PAGE: u16 = 50;

/// Loads the accessible workspaces and initial metadata for the selected workspace.
pub(crate) async fn load_workspace(
    api: &KchatClient,
    preferred_subdomain: Option<&str>,
) -> Result<WorkspaceSnapshot, String> {
    info!(?preferred_subdomain, "discovering kChat workspaces");
    let servers = api
        .list_servers()
        .await
        .map_err(|err| log_and_format_error("list_servers", &err))?;
    if servers.is_empty() {
        error!("kChat list_servers returned 0 workspaces");
        return Err(t!("app.no_workspace").into_owned());
    }

    let active_server_idx = pick_server_index(&servers, preferred_subdomain);
    let server = &servers[active_server_idx];
    let subdomain = &server.name;
    let team_id = server.team_id.unwrap_or(server.id);
    info!(subdomain = %subdomain, %team_id, total_servers = servers.len(), "loading workspace data");

    let (me, channels, members, categories) = tokio::try_join!(
        api.get_me(subdomain),
        api.list_team_channels(subdomain, team_id),
        api.list_channel_members(subdomain, team_id),
        api.list_channel_categories(subdomain, team_id),
    )
    .map_err(|err| log_and_format_error("workspace_bootstrap", &err))?;

    let dm_peers = collect_dm_peer_ids(&channels, me.id);
    let (users, status_list) = tokio::try_join!(
        api.get_users_by_ids(subdomain, &dm_peers),
        api.get_user_statuses_by_ids(subdomain, &dm_peers),
    )
    .map_err(|err| log_and_format_error("dm_peers_lookup", &err))?;

    info!(
        subdomain = %subdomain,
        channels = channels.len(),
        users = users.len(),
        "workspace loaded"
    );

    let statuses: HashMap<Uuid, PresenceState> = status_list
        .into_iter()
        .map(|entry| (entry.user_id, entry.status))
        .collect();

    Ok(WorkspaceSnapshot {
        servers,
        active_server_idx,
        me,
        channels,
        members,
        categories: categories.categories,
        users,
        statuses,
    })
}

/// Fetches the latest page of posts for `channel_id` and resolves any unknown authors.
pub(crate) async fn load_channel_posts(
    api: &KchatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    known_users: &HashSet<Uuid>,
) -> Result<(PostList, Vec<User>), String> {
    let query = ChannelPostsQuery {
        before: None,
        per_page: Some(INITIAL_POSTS_PER_PAGE),
    };
    let post_list = api
        .list_channel_posts(subdomain, channel_id, &query)
        .await
        .map_err(|err| log_and_format_error("list_channel_posts", &err))?;

    let missing_authors: Vec<Uuid> = post_list
        .posts
        .values()
        .map(|post| post.user_id)
        .filter(|id| !known_users.contains(id))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    let users = api
        .get_users_by_ids(subdomain, &missing_authors)
        .await
        .map_err(|err| log_and_format_error("post_authors_lookup", &err))?;

    info!(
        %channel_id,
        posts = post_list.order.len(),
        resolved_authors = users.len(),
        "channel posts loaded"
    );

    Ok((post_list, users))
}

/// Sends a new chat message (`POST /api/v4/posts`).
pub(crate) async fn send_post(
    api: &KchatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    message: String,
) -> Result<Post, String> {
    let request = CreatePostRequest {
        channel_id,
        message,
        root_id: None,
    };
    let post = api
        .create_post(subdomain, &request)
        .await
        .map_err(|err| log_and_format_error("create_post", &err))?;
    info!(%channel_id, post_id = %post.id, "post sent");
    Ok(post)
}

/// Refreshes workspace channels and channel memberships (unread counts) after a Pusher event.
pub(crate) async fn refresh_channels(
    api: &KchatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
) -> Result<(Vec<Channel>, Vec<ChannelMember>), String> {
    tokio::try_join!(
        api.list_team_channels(subdomain, team_id),
        api.list_channel_members(subdomain, team_id),
    )
    .map_err(|err| log_and_format_error("refresh_channels", &err))
}

/// Refreshes presence statuses for the given user IDs.
pub(crate) async fn refresh_statuses(
    api: &KchatClient,
    subdomain: &Subdomain,
    user_ids: &[Uuid],
) -> Result<HashMap<Uuid, PresenceState>, String> {
    let list = api
        .get_user_statuses_by_ids(subdomain, user_ids)
        .await
        .map_err(|err| log_and_format_error("refresh_statuses", &err))?;
    Ok(list
        .into_iter()
        .map(|entry| (entry.user_id, entry.status))
        .collect())
}

/// Sends a read receipt (`POST /api/v4/channels/members/me/view`).
pub(crate) async fn mark_channel_viewed(
    api: &KchatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
) -> Result<(), String> {
    api.view_channel(subdomain, channel_id, None)
        .await
        .map_err(|err| log_and_format_error("view_channel", &err))?;
    info!(%channel_id, "channel marked viewed");
    Ok(())
}

fn pick_server_index(servers: &[Server], preferred: Option<&str>) -> usize {
    preferred
        .and_then(|wanted| {
            servers
                .iter()
                .position(|server| server.name.as_str().eq_ignore_ascii_case(wanted))
        })
        .unwrap_or(0)
}

fn collect_dm_peer_ids(channels: &[Channel], me_id: Uuid) -> Vec<Uuid> {
    channels
        .iter()
        .filter(|ch| ch.kind == ChannelType::Direct)
        .filter_map(|ch| dm_peer_id(&ch.name, Some(me_id)))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect()
}

fn log_and_format_error(stage: &'static str, error: &kchat_api::ApiError) -> String {
    error!(stage, error = ?error, "kChat API request failed");
    format_api_error(error)
}

pub(crate) fn format_api_error(error: &kchat_api::ApiError) -> String {
    match error {
        kchat_api::ApiError::Unauthorized {
            status,
            code,
            reason,
        } => format_unauthorized_error(*status, code.as_deref(), reason.as_deref()),
        kchat_api::ApiError::RateLimited { .. } => t!("error.rate_limited").into_owned(),
        kchat_api::ApiError::Transport(_) => t!("error.network").into_owned(),
        kchat_api::ApiError::Decode(_) => t!("error.decode").into_owned(),
        _ => t!("error.unexpected").into_owned(),
    }
}

fn format_unauthorized_error(status: u16, code: Option<&str>, reason: Option<&str>) -> String {
    let combined = format!(
        "{} {}",
        code.unwrap_or_default(),
        reason.unwrap_or_default()
    )
    .to_ascii_lowercase();

    let base = if combined.contains("expired") {
        t!("error.token_expired").into_owned()
    } else if status == 403 || combined.contains("scope") || combined.contains("permission") {
        t!("error.token_missing_scope").into_owned()
    } else {
        t!("error.token_invalid").into_owned()
    };

    match reason.map(str::trim).filter(|s| !s.is_empty()) {
        Some(detail) => format!("{base} ({detail})"),
        None => base,
    }
}
