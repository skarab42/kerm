//! Asynchronous kChat API data loaders for M3.1 read-only view.

mod files;
mod status;
mod threads;

use std::collections::{HashMap, HashSet};

use kerm_chat_api::{
    ChannelPostsQuery, ChatClient, Subdomain,
    models::{
        channel::{Channel, ChannelCategory, ChannelMember, ChannelType},
        post::{AddReactionRequest, CreatePostRequest, PatchPostRequest, Post, PostList, Reaction},
        server::Server,
        thread::ThreadSummary,
        user::{PresenceState, UpdateUserStatusRequest, User, UserStatus},
    },
};
use rust_i18n::t;
use tracing::{error, info};
use uuid::Uuid;

pub(crate) use self::{
    files::{
        SendAttachmentsParams, download_file, download_file_prefix, send_post_with_attachments,
    },
    status::{clear_my_custom_status, set_my_custom_status},
    threads::{load_post_thread, load_unread_threads, mark_thread_read, send_thread_reply},
};
use crate::{
    action::WorkspaceSnapshot,
    format::sanitize_terminal_text,
    state::{POSTS_PAGE_SIZE, dm_peer_id},
};

/// Typed loader failure preserving auth vs transient classification for runtime routing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LoadError {
    pub(crate) is_unauthorized: bool,
    pub(crate) message: String,
}

/// Refreshed sidebar metadata returned after a realtime channel or post event.
#[derive(Debug)]
pub(crate) struct ChannelsRefreshSnapshot {
    pub(crate) channels: Vec<Channel>,
    pub(crate) members: Vec<ChannelMember>,
    pub(crate) categories: Vec<ChannelCategory>,
    pub(crate) users: Vec<User>,
    pub(crate) statuses: HashMap<Uuid, PresenceState>,
    pub(crate) unread_threads: Vec<ThreadSummary>,
}

/// Loads the accessible workspaces and initial metadata for the selected workspace.
pub(crate) async fn load_workspace(
    api: &ChatClient,
    preferred_subdomain: Option<&str>,
) -> Result<WorkspaceSnapshot, LoadError> {
    info!(?preferred_subdomain, "discovering kChat workspaces");
    let servers = api
        .list_servers()
        .await
        .map_err(|err| log_and_format_error("list_servers", &err))?;
    if servers.is_empty() {
        error!("kChat list_servers returned 0 workspaces");
        return Err(LoadError {
            is_unauthorized: false,
            message: t!("app.no_workspace").into_owned(),
        });
    }

    let active_server_idx = pick_server_index(&servers, preferred_subdomain);
    load_workspace_details(api, servers, active_server_idx).await
}

async fn load_workspace_details(
    api: &ChatClient,
    servers: Vec<Server>,
    active_server_idx: usize,
) -> Result<WorkspaceSnapshot, LoadError> {
    let server = &servers[active_server_idx];
    let subdomain = &server.name;
    let team_id = server.effective_team_id();
    info!(subdomain = %subdomain, %team_id, total_servers = servers.len(), "loading workspace data");

    let (me, channels, members, categories) = tokio::try_join!(
        api.get_me(subdomain),
        api.list_team_channels(subdomain, team_id),
        api.list_channel_members(subdomain, team_id),
        api.list_channel_categories(subdomain, team_id),
    )
    .map_err(|err| log_and_format_error("workspace_bootstrap", &err))?;

    let dm_peers = collect_dm_peer_ids(&channels, me.id);
    let mut status_ids = dm_peers.clone();
    if !status_ids.contains(&me.id) {
        status_ids.push(me.id);
    }
    let (users, status_list) = tokio::try_join!(
        api.get_users_by_ids(subdomain, &dm_peers),
        api.get_user_statuses_by_ids(subdomain, &status_ids),
    )
    .map_err(|err| log_and_format_error("dm_peers_lookup", &err))?;
    let unread_threads = load_unread_threads(api, subdomain, team_id).await;
    let custom_emojis = api
        .list_custom_emojis(subdomain, 0, 200)
        .await
        .unwrap_or_default();

    info!(
        subdomain = %subdomain,
        channels = channels.len(),
        users = users.len(),
        "workspace loaded"
    );

    let statuses = status_list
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
        unread_threads,
        custom_emojis,
    })
}

/// Fetches a page of posts for `channel_id` (optionally strictly older than `before`)
/// and resolves any unknown authors.
pub(crate) async fn load_channel_posts(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    before: Option<Uuid>,
    known_users: &HashSet<Uuid>,
) -> Result<(PostList, Vec<User>), LoadError> {
    let query = ChannelPostsQuery {
        before,
        per_page: Some(POSTS_PAGE_SIZE),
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
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
    message: String,
) -> Result<Post, LoadError> {
    let request = CreatePostRequest {
        channel_id,
        message,
        root_id: None,
        file_ids: Vec::new(),
    };
    let post = api
        .create_post(subdomain, &request)
        .await
        .map_err(|err| log_and_format_error("create_post", &err))?;
    info!(%channel_id, post_id = %post.id, "post sent");
    Ok(post)
}

/// Refreshes workspace channels, memberships, categories, and any newly discovered DM peers.
pub(crate) async fn refresh_channels(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    me_id: Option<Uuid>,
    known_users: &HashSet<Uuid>,
) -> Result<ChannelsRefreshSnapshot, LoadError> {
    let (channels, members, categories) = tokio::try_join!(
        api.list_team_channels(subdomain, team_id),
        api.list_channel_members(subdomain, team_id),
        api.list_channel_categories(subdomain, team_id),
    )
    .map_err(|err| log_and_format_error("refresh_channels", &err))?;

    let missing_peers: Vec<Uuid> = me_id.map_or_default(|me| {
        collect_dm_peer_ids(&channels, me)
            .into_iter()
            .filter(|id| !known_users.contains(id))
            .collect()
    });

    let (users, status_list) = tokio::try_join!(
        api.get_users_by_ids(subdomain, &missing_peers),
        api.get_user_statuses_by_ids(subdomain, &missing_peers),
    )
    .map_err(|err| log_and_format_error("refresh_dm_peers", &err))?;
    let unread_threads = load_unread_threads(api, subdomain, team_id).await;

    let statuses = status_list
        .into_iter()
        .map(|entry| (entry.user_id, entry.status))
        .collect();

    Ok(ChannelsRefreshSnapshot {
        channels,
        members,
        categories: categories.categories,
        users,
        statuses,
        unread_threads,
    })
}

/// Refreshes presence statuses for the given user IDs.
pub(crate) async fn refresh_statuses(
    api: &ChatClient,
    subdomain: &Subdomain,
    user_ids: &[Uuid],
) -> Result<HashMap<Uuid, PresenceState>, LoadError> {
    let list = api
        .get_user_statuses_by_ids(subdomain, user_ids)
        .await
        .map_err(|err| log_and_format_error("refresh_statuses", &err))?;
    Ok(list
        .into_iter()
        .map(|entry| (entry.user_id, entry.status))
        .collect())
}

/// Updates the authenticated user's presence status (`PUT /api/v4/users/me/status`).
pub(crate) async fn update_my_status(
    api: &ChatClient,
    subdomain: &Subdomain,
    user_id: Uuid,
    status: PresenceState,
) -> Result<UserStatus, LoadError> {
    let request = UpdateUserStatusRequest { user_id, status };
    let updated = api
        .update_my_status(subdomain, &request)
        .await
        .map_err(|err| log_and_format_error("update_my_status", &err))?;
    info!(status = updated.status.as_str(), "user presence updated");
    Ok(updated)
}

/// Updates an existing post's message body (`PUT /api/v4/posts/:postId/patch`).
pub(crate) async fn edit_post(
    api: &ChatClient,
    subdomain: &Subdomain,
    post_id: Uuid,
    message: String,
) -> Result<Post, LoadError> {
    let request = PatchPostRequest { message };
    let post = api
        .patch_post(subdomain, post_id, &request)
        .await
        .map_err(|err| log_and_format_error("edit_post", &err))?;
    info!(%post_id, "post updated");
    Ok(post)
}

/// Permanently deletes a post (`DELETE /api/v4/posts/:postId`).
pub(crate) async fn delete_post(
    api: &ChatClient,
    subdomain: &Subdomain,
    post_id: Uuid,
) -> Result<(), LoadError> {
    api.delete_post(subdomain, post_id)
        .await
        .map_err(|err| log_and_format_error("delete_post", &err))?;
    info!(%post_id, "post deleted");
    Ok(())
}

/// Adds an emoji reaction to a post (`POST /api/v4/reactions`).
pub(crate) async fn add_reaction(
    api: &ChatClient,
    subdomain: &Subdomain,
    user_id: Uuid,
    post_id: Uuid,
    emoji_name: String,
) -> Result<Reaction, LoadError> {
    let request = AddReactionRequest {
        user_id,
        post_id,
        emoji_name,
    };
    let reaction = api
        .add_reaction(subdomain, &request)
        .await
        .map_err(|err| log_and_format_error("add_reaction", &err))?;
    info!(%post_id, emoji = %reaction.emoji_name, "reaction added");
    Ok(reaction)
}

/// Removes the authenticated user's emoji reaction from a post
/// (`DELETE /api/v4/users/me/posts/:postId/reactions/:emojiName`).
pub(crate) async fn remove_reaction(
    api: &ChatClient,
    subdomain: &Subdomain,
    post_id: Uuid,
    emoji_name: &str,
) -> Result<(), LoadError> {
    api.remove_reaction(subdomain, post_id, emoji_name)
        .await
        .map_err(|err| log_and_format_error("remove_reaction", &err))?;
    info!(%post_id, emoji = emoji_name, "reaction removed");
    Ok(())
}

/// Sends a read receipt (`POST /api/v4/channels/members/me/view`).
pub(crate) async fn mark_channel_viewed(
    api: &ChatClient,
    subdomain: &Subdomain,
    channel_id: Uuid,
) -> Result<(), LoadError> {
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

pub(super) fn log_and_format_error(
    stage: &'static str,
    error: &kerm_chat_api::ApiError,
) -> LoadError {
    error!(stage, error = ?error, "kChat API request failed");
    LoadError {
        is_unauthorized: matches!(error, kerm_chat_api::ApiError::Unauthorized { .. }),
        message: format_api_error(error),
    }
}

pub(crate) fn format_api_error(error: &kerm_chat_api::ApiError) -> String {
    match error {
        kerm_chat_api::ApiError::Unauthorized {
            status,
            code,
            reason,
        } => format_unauthorized_error(*status, code.as_deref(), reason.as_deref()),
        kerm_chat_api::ApiError::RateLimited { .. } => t!("error.rate_limited").into_owned(),
        kerm_chat_api::ApiError::Transport(_) => t!("error.network").into_owned(),
        kerm_chat_api::ApiError::Decode(_) => t!("error.decode").into_owned(),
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

    match reason
        .map(sanitize_terminal_text)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
    {
        Some(detail) => format!("{base} ({detail})"),
        None => base,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashSet,
        io::{Read, Write},
        net::TcpListener,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
    };

    use kerm_chat_api::{ApiError, BearerToken, ChatClient, HostResolver, Subdomain, Url};
    use uuid::Uuid;

    use super::{format_api_error, load_channel_posts};

    #[test]
    fn formats_and_sanitizes_unauthorized_rate_limit_decode_and_http_errors() {
        let err = ApiError::Unauthorized {
            status: 401,
            code: Some("not_authorized".to_owned()),
            reason: Some("Token expired\x1b[2J".to_owned()),
        };
        let msg = format_api_error(&err);
        assert!(msg.contains("401"));
        assert!(msg.contains("Token expired"));
        assert!(!msg.contains('\x1b'));

        let forbidden = ApiError::Unauthorized {
            status: 403,
            code: None,
            reason: None,
        };
        assert!(format_api_error(&forbidden).contains("403"));

        let rate = ApiError::RateLimited {
            retry_after_secs: Some(5),
        };
        assert_ne!(format_api_error(&rate), "");

        let decode_err = serde_json::from_str::<serde_json::Value>("not-json")
            .err()
            .map(ApiError::Decode);
        assert!(decode_err.is_some_and(|e| format_api_error(&e).contains("kerm-chat.log")));

        let http_err = ApiError::HttpStatus {
            status: 500,
            message: "boom".to_owned(),
        };
        assert!(format_api_error(&http_err).contains("kerm-chat.log"));
    }

    #[tokio::test]
    async fn load_channel_posts_skips_users_lookup_when_all_authors_are_known()
    -> Result<(), Box<dyn std::error::Error>> {
        let ch_id = Uuid::from_u128(1);
        let post_id = Uuid::from_u128(2);
        let known_uid = Uuid::from_u128(3);
        let body = format!(
            r#"{{"order":["{post_id}"],"posts":{{"{post_id}":{{"id":"{post_id}","channel_id":"{ch_id}","user_id":"{known_uid}","message":"hi","create_at":1700000000000}}}},"next_post_id":"","prev_post_id":"","has_next":false}}"#
        );
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let requests = Arc::new(AtomicUsize::new(0));
        let reqs_bg = Arc::clone(&requests);
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0_u8; 2048];
                let _ = stream.read(&mut buf);
                reqs_bg.fetch_add(1, Ordering::SeqCst);
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        });

        let url = Url::parse(&format!("http://{addr}"))?;
        let token = BearerToken::parse("ik_loader_test_token")?;
        let api =
            ChatClient::with_resolver(&token, HostResolver::with_overrides(url.clone(), url))?;
        let sub = Subdomain::parse("acme")?;
        let known = HashSet::from([known_uid]);

        let (list, users) = load_channel_posts(&api, &sub, ch_id, None, &known)
            .await
            .map_err(|e| e.message)?;
        assert_eq!(list.order, vec![post_id]);
        assert!(users.is_empty());
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        Ok(())
    }
}
