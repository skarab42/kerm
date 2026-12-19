//! Asynchronous kChat API data loaders for M3.1 read-only view.

mod channels;
mod dm;
mod drafts;
mod errors;
mod files;
mod meet;
mod posts;
mod scheduled;
mod search;
mod status;
mod threads;
mod workspace_target;

use std::{
    collections::{HashMap, HashSet},
    hash::BuildHasher,
};

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::{
        channel::{Channel, ChannelCategory, ChannelMember, ChannelType},
        post::PostList,
        server::Server,
        user::{PresenceState, UpdateUserStatusRequest, User, UserStatus},
    },
};
use tracing::{error, info};
use uuid::Uuid;

use self::errors::log_and_format_sign_in_error;
pub use self::{
    channels::{update_category_mute, update_channel_notify_props},
    dm::{TEAM_USERS_PER_PAGE, create_direct_channel, list_team_users, search_users},
    drafts::{delete_draft, load_drafts, upsert_draft},
    errors::{LoadError, LoadErrorKind, LoadErrorReason, classify_api_error, log_and_format_error},
    files::{
        AttachmentPostRequest, download_file, download_file_prefix, send_post_with_attachments,
        upload_pending_attachments,
    },
    meet::{
        MeetLaunchRequest, MeetSpawnError, build_kerm_meet_args, cancel_or_decline_conference,
        clean_https_browser_url, find_kerm_meet_binary, spawn_kerm_meet_blocking,
        start_or_answer_conference,
    },
    posts::{
        add_reaction, delete_post, edit_post, get_post, load_channel_posts, mark_channel_viewed,
        remove_reaction, send_post,
    },
    scheduled::{
        ScheduledPostMutation, ScheduledPostOutcome, SendScheduledNowOutcome,
        apply_scheduled_post_mutation, load_scheduled_posts, send_scheduled_post_now,
    },
    search::{load_flagged_post_ids, load_flagged_posts, load_search_posts, set_post_flagged},
    status::{clear_my_custom_status, set_my_custom_status},
    threads::{
        ThreadMutation, UnreadThreadsTotals, apply_thread_mutation, load_post_thread,
        load_threads_list, load_unread_threads_totals, send_thread_reply,
    },
    workspace_target::WorkspaceTarget,
};
use crate::model::{WorkspaceSnapshot, dm_peer_id};

/// Refreshed sidebar metadata returned after a realtime channel or post event.
#[derive(Debug)]
pub struct ChannelsRefreshSnapshot {
    /// Updated channel list.
    pub channels: Vec<Channel>,
    /// Updated channel membership records.
    pub members: Vec<ChannelMember>,
    /// Updated sidebar categories.
    pub categories: Vec<ChannelCategory>,
    /// Updated category display order.
    pub category_order: Vec<String>,
    /// Newly resolved user profiles.
    pub users: Vec<User>,
    /// Refreshed user presence statuses.
    pub statuses: HashMap<Uuid, PresenceState>,
    /// Updated unread followed-thread totals.
    pub unread_threads_totals: UnreadThreadsTotals,
}

/// Loads the accessible workspaces and initial metadata for the selected workspace.
///
/// # Errors
///
/// Returns [`LoadError`] if workspace discovery, selection, or initial bootstrap fails.
pub async fn load_workspace(
    api: &ChatClient,
    target: WorkspaceTarget<'_>,
    before_drafts: impl AsyncFnOnce(&Subdomain, Uuid),
) -> Result<WorkspaceSnapshot, LoadError> {
    info!(?target, "discovering kChat workspaces");
    let servers = api
        .list_servers()
        .await
        .map_err(|err| log_and_format_sign_in_error("list_servers", &err))?;
    if servers.is_empty() {
        error!("kChat list_servers returned 0 workspaces");
        return Err(LoadError::other(LoadErrorReason::NoWorkspace));
    }

    let active_server_idx = target.select(&servers)?;
    load_workspace_details(api, servers, active_server_idx, target, before_drafts).await
}

async fn load_workspace_details(
    api: &ChatClient,
    servers: Vec<Server>,
    active_server_idx: usize,
    target: WorkspaceTarget<'_>,
    before_drafts: impl AsyncFnOnce(&Subdomain, Uuid),
) -> Result<WorkspaceSnapshot, LoadError> {
    let subdomain = &servers[active_server_idx].name;
    let team_id = servers[active_server_idx].effective_team_id();
    info!(subdomain = %subdomain, %team_id, total_servers = servers.len(), "loading workspace data");

    let (me, channels, members, categories) = tokio::try_join!(
        api.get_me(subdomain),
        api.list_team_channels(subdomain, team_id),
        api.list_channel_members(subdomain, team_id),
        api.list_channel_categories(subdomain, team_id),
    )
    .map_err(|err| target.format_error("workspace_bootstrap", &err))?;

    let dm_peers = collect_dm_peer_ids(&channels, me.id);
    let mut status_ids = dm_peers.clone();
    if !status_ids.contains(&me.id) {
        status_ids.push(me.id);
    }
    let (users, status_list) = tokio::try_join!(
        api.get_users_by_ids(subdomain, &dm_peers),
        api.get_user_statuses_by_ids(subdomain, &status_ids),
    )
    .map_err(|err| target.format_error("dm_peers_lookup", &err))?;
    let extras = load_workspace_extras(api, subdomain, team_id, me.id, before_drafts).await;
    info!(subdomain = %subdomain, channels = channels.len(), users = users.len(), "workspace loaded");
    Ok(WorkspaceSnapshot {
        servers,
        active_server_idx,
        me,
        channels,
        members,
        categories: categories.categories,
        category_order: categories.order,
        users,
        statuses: status_list
            .into_iter()
            .map(|e| (e.user_id, e.status))
            .collect(),
        unread_threads_totals: extras.unread_threads_totals,
        drafts: extras.drafts,
        scheduled_posts: extras.scheduled_posts,
        flagged_post_ids: extras.flagged_post_ids,
        custom_emojis: extras.custom_emojis,
    })
}

struct WorkspaceExtras {
    unread_threads_totals: UnreadThreadsTotals,
    drafts: Vec<kerm_chat_api::models::draft::Draft>,
    scheduled_posts: Vec<kerm_chat_api::models::scheduled::ScheduledPost>,
    flagged_post_ids: HashSet<Uuid>,
    custom_emojis: Vec<kerm_chat_api::models::emoji::CustomEmoji>,
}

async fn load_workspace_extras(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    me_id: Uuid,
    before_drafts: impl AsyncFnOnce(&Subdomain, Uuid),
) -> WorkspaceExtras {
    let (unread_threads_totals, drafts, scheduled_posts, flagged_post_ids, custom_emojis) = tokio::join!(
        load_unread_threads_totals(api, subdomain, team_id),
        async {
            before_drafts(subdomain, me_id).await;
            load_drafts(api, subdomain, team_id).await
        },
        async {
            load_scheduled_posts(api, subdomain, team_id)
                .await
                .unwrap_or_else(|err| {
                    tracing::warn!(
                        subdomain = %subdomain,
                        %team_id,
                        error = %err,
                        "failed to load scheduled posts during bootstrap"
                    );
                    Vec::new()
                })
        },
        load_flagged_post_ids(api, subdomain, team_id),
        load_custom_emojis(api, subdomain),
    );
    WorkspaceExtras {
        unread_threads_totals,
        drafts,
        scheduled_posts,
        flagged_post_ids,
        custom_emojis,
    }
}

async fn load_custom_emojis(
    api: &ChatClient,
    subdomain: &Subdomain,
) -> Vec<kerm_chat_api::models::emoji::CustomEmoji> {
    match api.list_custom_emojis(subdomain, 0, 200).await {
        Ok(emojis) => emojis,
        Err(err) => {
            tracing::warn!(
                subdomain = %subdomain,
                error = ?err,
                "failed to load custom emojis; continuing without custom emojis"
            );
            Vec::new()
        }
    }
}

/// Refreshes workspace channels, memberships, categories, and any newly discovered DM peers.
///
/// # Errors
///
/// Returns [`LoadError`] if refreshing channels or DM peer profiles fails.
pub async fn refresh_channels<S: BuildHasher + Sync>(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    me_id: Option<Uuid>,
    known_users: &HashSet<Uuid, S>,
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
    let unread_threads_totals = load_unread_threads_totals(api, subdomain, team_id).await;

    let statuses = status_list
        .into_iter()
        .map(|entry| (entry.user_id, entry.status))
        .collect();

    Ok(ChannelsRefreshSnapshot {
        channels,
        members,
        categories: categories.categories,
        category_order: categories.order,
        users,
        statuses,
        unread_threads_totals,
    })
}

/// Refreshes presence statuses for the given user IDs.
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn refresh_statuses(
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
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn update_my_status(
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

fn collect_dm_peer_ids(channels: &[Channel], me_id: Uuid) -> Vec<Uuid> {
    channels
        .iter()
        .filter(|ch| ch.kind == ChannelType::Direct)
        .filter_map(|ch| dm_peer_id(&ch.name, Some(me_id)))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect()
}

pub(super) fn collect_missing_author_ids<S: BuildHasher>(
    post_list: &PostList,
    known_users: &HashSet<Uuid, S>,
) -> Vec<Uuid> {
    post_list
        .posts
        .values()
        .flat_map(|post| {
            std::iter::once(post.user_id).chain(
                post.permalink_embeds()
                    .into_iter()
                    .map(|embed| embed.post.user_id),
            )
        })
        .filter(|id| !known_users.contains(id))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect()
}

pub(super) async fn resolve_missing_authors<S: BuildHasher + Sync>(
    api: &ChatClient,
    subdomain: &Subdomain,
    post_list: &PostList,
    known_users: &HashSet<Uuid, S>,
    stage: &'static str,
) -> Result<Vec<User>, LoadError> {
    let missing_authors = collect_missing_author_ids(post_list, known_users);

    api.get_users_by_ids(subdomain, &missing_authors)
        .await
        .map_err(|err| log_and_format_error(stage, &err))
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

    use kerm_chat_api::{
        ApiError, BearerToken, ChatClient, HostResolver, PostPageCursor, Subdomain, Url,
    };
    use uuid::Uuid;

    use super::{
        LoadErrorReason, classify_api_error, collect_missing_author_ids, load_channel_posts,
    };

    fn permalink_embed_json(post_id: Uuid, user_id: Uuid) -> serde_json::Value {
        serde_json::json!({
            "type": "permalink",
            "data": {
                "post_id": post_id,
                "post": {
                    "id": post_id,
                    "channel_id": Uuid::from_u128(99),
                    "user_id": user_id,
                    "message": "quoted",
                    "create_at": 1_700_000_000_000_u64
                }
            }
        })
    }

    #[test]
    fn collect_missing_author_ids_includes_quoted_permalink_authors_and_skips_known()
    -> Result<(), serde_json::Error> {
        let post_id = Uuid::from_u128(2);
        let known_author = Uuid::from_u128(10);
        let quoted_unknown_author = Uuid::from_u128(20);
        let quoted_known_author = Uuid::from_u128(30);
        let list: kerm_chat_api::models::post::PostList =
            serde_json::from_value(serde_json::json!({
                "order": [post_id],
                "posts": {
                    post_id.to_string(): {
                        "id": post_id,
                        "channel_id": Uuid::from_u128(1),
                        "user_id": known_author,
                        "message": "check this",
                        "create_at": 1_700_000_000_000_u64,
                        "metadata": {
                            "embeds": [
                                permalink_embed_json(Uuid::from_u128(3), quoted_unknown_author),
                                permalink_embed_json(Uuid::from_u128(4), quoted_known_author)
                            ]
                        }
                    }
                }
            }))?;

        let known = HashSet::from([known_author, quoted_known_author]);
        assert_eq!(
            collect_missing_author_ids(&list, &known),
            vec![quoted_unknown_author]
        );
        Ok(())
    }

    #[test]
    fn classifies_and_sanitizes_unauthorized_rate_limit_decode_and_http_errors() {
        let err = ApiError::Unauthorized {
            code: Some("not_authorized".to_owned()),
            reason: Some("Token expired\x1b[2J".to_owned()),
        };
        assert_eq!(
            classify_api_error(&err),
            LoadErrorReason::TokenExpired(Some("Token expired".to_owned()))
        );

        let forbidden = ApiError::Forbidden {
            code: None,
            reason: None,
        };
        assert_eq!(
            classify_api_error(&forbidden),
            LoadErrorReason::Forbidden(None)
        );

        let rate = ApiError::RateLimited {
            retry_after_secs: Some(5),
        };
        assert_eq!(classify_api_error(&rate), LoadErrorReason::RateLimited);

        let decode_err = serde_json::from_str::<serde_json::Value>("not-json")
            .err()
            .map(ApiError::Decode);
        assert!(decode_err.is_some_and(|e| classify_api_error(&e) == LoadErrorReason::Decode));

        let http_err = ApiError::HttpStatus {
            status: 500,
            message: "boom".to_owned(),
        };
        assert_eq!(classify_api_error(&http_err), LoadErrorReason::Unexpected);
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
                if stream.read(&mut buf).is_err() {
                    return;
                }
                reqs_bg.fetch_add(1, Ordering::SeqCst);
                if stream.write_all(resp.as_bytes()).is_ok() {
                    drop(stream.flush());
                }
            }
        });

        let url = Url::parse(&format!("http://{addr}"))?;
        let token = BearerToken::parse("ik_loader_test_token")?;
        let api =
            ChatClient::with_resolver(&token, HostResolver::with_overrides(url.clone(), url))?;
        let sub = Subdomain::parse("acme")?;
        let known = HashSet::from([known_uid]);

        let (list, users) =
            load_channel_posts(&api, &sub, ch_id, PostPageCursor::Latest, &known).await?;
        assert_eq!(list.order, vec![post_id]);
        assert!(users.is_empty());
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        Ok(())
    }
}
