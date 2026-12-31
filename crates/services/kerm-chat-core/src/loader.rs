//! Asynchronous kChat API data loaders for M3.1 read-only view.

mod channels;
mod dm;
mod drafts;
mod errors;
mod external_image;
mod files;
mod mark_all_read;
mod meet;
mod posts;
mod reminders;
mod scheduled;
mod search;
mod status;
mod threads;
mod workspace;
mod workspace_target;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    hash::BuildHasher,
};

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::{
        channel::{Channel, ChannelCategory, ChannelMember, ChannelType},
        post::{Post, PostList},
        user::{PresenceState, UpdateUserStatusRequest, User, UserStatus},
    },
};
use tracing::info;
use uuid::Uuid;

use self::errors::log_and_format_sign_in_error;
pub use self::{
    channels::{
        BrowseChannelsQuery, add_channel_member, archive_channel, browse_team_channels,
        cancel_pending_guest_invite, convert_group_message_to_private_channel, create_channel,
        create_channel_category, delete_channel_category, is_quota_or_forbidden_error,
        join_channel, list_deleted_team_channels, list_public_team_channels,
        load_channel_info_snapshot, load_channel_members_page, load_channel_stats,
        load_show_unread_section, mark_channels_read, patch_channel, remove_channel_member,
        restore_channel, search_channels, set_channel_member_admin, set_collapse_previews,
        set_show_unread_section, update_channel_categories, update_channel_category,
        update_channel_category_order, update_channel_notify_props, update_channel_privacy,
    },
    dm::{
        TEAM_USERS_PER_PAGE, create_direct_channel, create_group_channel, list_team_users,
        search_group_channels, search_users, set_conversation_visibility,
    },
    drafts::{DraftUpsert, delete_draft, load_drafts, upsert_draft},
    errors::{LoadError, LoadErrorKind, LoadErrorReason, classify_api_error, log_and_format_error},
    external_image::{
        ExternalImageClient, ExternalImageError, ExternalImageFetchContext,
        MAX_EXTERNAL_IMAGE_BYTES, fetch_external_image,
    },
    files::{
        AttachmentPostRequest, download_file, download_file_prefix, send_post_with_attachments,
        upload_pending_attachments,
    },
    mark_all_read::{MARK_ALL_READ_CONCURRENCY, mark_all_read},
    meet::{
        MeetLaunchRequest, MeetSpawnError, build_kerm_meet_args, cancel_or_decline_conference,
        clean_https_browser_url, find_kerm_meet_binary, spawn_kerm_meet_blocking,
        start_or_answer_conference,
    },
    posts::{
        ForwardPostDestination, ForwardedPostOutcome, acknowledge_post, add_reaction, delete_post,
        edit_post, forward_post, get_post, load_channel_posts, load_deleted_posts,
        load_pinned_posts, load_post_edit_history, load_post_info, mark_channel_viewed,
        mark_post_unread, move_thread, pin_post, remove_reaction, restore_post_version, send_post,
        unacknowledge_post, unpin_post,
    },
    reminders::{LoadedReminders, delete_reminder, load_reminders, set_post_reminder},
    scheduled::{
        ScheduledPostMutation, ScheduledPostOutcome, SendScheduledNowOutcome,
        apply_scheduled_post_mutation, load_scheduled_posts, send_scheduled_post_now,
    },
    search::{
        SEARCH_PAGE_SIZE, SearchQueryParams, load_flagged_post_ids, load_flagged_posts,
        load_search_files, load_search_posts, set_post_flagged,
    },
    status::{clear_my_custom_status, refresh_me, refresh_users, set_my_custom_status},
    threads::{
        ThreadMutation, UnreadThreadsTotals, apply_thread_mutation, load_post_thread,
        load_threads_list, load_unread_threads_totals, send_thread_reply,
    },
    workspace::{
        load_conferences, load_servers, load_workspace, refresh_custom_emojis, verify_token,
        verify_token_servers,
    },
    workspace_target::WorkspaceTarget,
};
use crate::model::dm_peer_id;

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

pub(super) fn collect_dm_peer_ids(channels: &[Channel], me_id: Uuid) -> Vec<Uuid> {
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
    collect_missing_author_ids_from_posts(&post_list.posts, known_users)
}

pub(super) fn collect_missing_author_ids_from_posts<S: BuildHasher>(
    posts: &BTreeMap<Uuid, Post>,
    known_users: &HashSet<Uuid, S>,
) -> Vec<Uuid> {
    posts
        .values()
        .flat_map(|post| {
            std::iter::once(post.user_id)
                .chain(
                    post.permalink_embeds()
                        .into_iter()
                        .map(|embed| embed.post.user_id),
                )
                .chain(post.acknowledgements().iter().map(|ack| ack.user_id))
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
    resolve_missing_user_ids(api, subdomain, &missing_authors, stage).await
}

pub(super) async fn resolve_missing_user_ids(
    api: &ChatClient,
    subdomain: &Subdomain,
    missing_user_ids: &[Uuid],
    stage: &'static str,
) -> Result<Vec<User>, LoadError> {
    if missing_user_ids.is_empty() {
        return Ok(Vec::new());
    }
    api.get_users_by_ids(subdomain, missing_user_ids)
        .await
        .map_err(|err| log_and_format_error(stage, &err))
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashSet,
        io::{BufRead, BufReader, Read, Write},
        net::{Shutdown, TcpListener, TcpStream},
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
        LoadErrorReason, SearchQueryParams, classify_api_error, collect_missing_author_ids,
        load_channel_posts, load_pinned_posts, load_search_files, load_search_posts, pin_post,
        unpin_post,
    };

    /// Drains a complete HTTP/1.1 request (request line, headers through `\r\n`, and any
    /// `Content-Length` body) so closing the socket never sends a TCP RST on unread bytes.
    pub(super) fn read_http_request(stream: &mut TcpStream) -> std::io::Result<String> {
        let mut reader = BufReader::new(stream);
        let mut raw = String::new();
        let mut content_length = 0_usize;

        loop {
            let mut line = String::new();
            if reader.read_line(&mut line)? == 0 {
                break;
            }
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
                && let Ok(len) = value.trim().parse::<usize>()
            {
                content_length = len;
            }
            raw.push_str(&line);
            if line == "\r\n" || line == "\n" {
                break;
            }
        }

        if content_length > 0 {
            let mut body = vec![0_u8; content_length];
            reader.read_exact(&mut body)?;
            raw.push_str(&String::from_utf8_lossy(&body));
        }
        Ok(raw)
    }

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

    pub(super) fn http_json_response(status: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    pub(super) struct MockApi {
        pub(super) api: ChatClient,
        pub(super) sub: Subdomain,
        pub(super) requests: Arc<AtomicUsize>,
        pub(super) recorded: std::sync::mpsc::Receiver<String>,
    }

    pub(super) fn spawn_mock_api(
        responses: Vec<String>,
    ) -> Result<MockApi, Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let requests = Arc::new(AtomicUsize::new(0));
        let reqs_bg = Arc::clone(&requests);
        let (tx, recorded) = std::sync::mpsc::channel();
        thread::spawn(move || {
            for resp in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let Ok(raw) = read_http_request(&mut stream) else {
                    return;
                };
                drop(tx.send(raw));
                reqs_bg.fetch_add(1, Ordering::SeqCst);
                if stream.write_all(resp.as_bytes()).is_ok() {
                    drop(stream.flush());
                    drop(stream.shutdown(Shutdown::Write));
                }
            }
        });
        let url = Url::parse(&format!("http://{addr}"))?;
        let token = BearerToken::parse("ik_loader_test_token")?;
        let api =
            ChatClient::with_resolver(&token, HostResolver::with_overrides(url.clone(), url))?;
        let sub = Subdomain::parse("acme")?;
        Ok(MockApi {
            api,
            sub,
            requests,
            recorded,
        })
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
        let mock = spawn_mock_api(vec![http_json_response("200 OK", &body)])?;
        let known = HashSet::from([known_uid]);

        let (list, users) =
            load_channel_posts(&mock.api, &mock.sub, ch_id, PostPageCursor::Latest, &known).await?;
        assert_eq!(list.order, vec![post_id]);
        assert!(users.is_empty());
        assert_eq!(mock.requests.load(Ordering::SeqCst), 1);
        Ok(())
    }

    #[tokio::test]
    async fn load_pinned_posts_resolves_missing_authors() -> Result<(), Box<dyn std::error::Error>>
    {
        let ch_id = Uuid::from_u128(10);
        let post_id = Uuid::from_u128(11);
        let missing_uid = Uuid::from_u128(12);
        let pinned_body = format!(
            r#"{{"order":["{post_id}"],"posts":{{"{post_id}":{{"id":"{post_id}","channel_id":"{ch_id}","user_id":"{missing_uid}","message":"pinned","create_at":1700000000000,"is_pinned":true}}}},"next_post_id":"","prev_post_id":"","has_next":false}}"#
        );
        let users_body = format!(r#"[{{"id":"{missing_uid}","username":"alice"}}]"#);
        let mock = spawn_mock_api(vec![
            http_json_response("200 OK", &pinned_body),
            http_json_response("200 OK", &users_body),
        ])?;

        let (list, users) = load_pinned_posts(&mock.api, &mock.sub, ch_id, &HashSet::new()).await?;
        assert_eq!(list.order, vec![post_id]);
        assert_eq!(users.len(), 1);
        assert_eq!(users[0].id, missing_uid);
        assert_eq!(mock.requests.load(Ordering::SeqCst), 2);
        Ok(())
    }

    #[tokio::test]
    async fn pin_and_unpin_post_loaders_succeed_and_propagate_errors()
    -> Result<(), Box<dyn std::error::Error>> {
        let post_id = Uuid::from_u128(55);
        let ok_resp = http_json_response("200 OK", r#"{"status":"OK"}"#);
        let err_resp = http_json_response(
            "403 Forbidden",
            r#"{"id":"api.context.permissions.app_error","message":"forbidden"}"#,
        );
        let mock = spawn_mock_api(vec![ok_resp.clone(), ok_resp, err_resp])?;

        pin_post(&mock.api, &mock.sub, post_id).await?;
        unpin_post(&mock.api, &mock.sub, post_id).await?;
        let err = pin_post(&mock.api, &mock.sub, post_id).await.err();
        assert!(matches!(
            err.map(|e| e.reason),
            Some(LoadErrorReason::Forbidden(_))
        ));
        Ok(())
    }

    #[tokio::test]
    async fn load_search_posts_resolves_matches_and_missing_authors()
    -> Result<(), Box<dyn std::error::Error>> {
        let team_id = Uuid::from_u128(100);
        let ch_id = Uuid::from_u128(101);
        let post_id = Uuid::from_u128(102);
        let missing_uid = Uuid::from_u128(103);
        let search_body = format!(
            r#"{{"order":["{post_id}"],"posts":{{"{post_id}":{{"id":"{post_id}","channel_id":"{ch_id}","user_id":"{missing_uid}","message":"deploy ok","create_at":1700000000000}}}},"matches":{{"{post_id}":["deploy"]}},"has_next":false}}"#
        );
        let users_body = format!(r#"[{{"id":"{missing_uid}","username":"bob"}}]"#);
        let mock = spawn_mock_api(vec![
            http_json_response("200 OK", &search_body),
            http_json_response("200 OK", &users_body),
        ])?;

        let (results, users) = load_search_posts(
            &mock.api,
            &mock.sub,
            team_id,
            SearchQueryParams::new("deploy"),
            &HashSet::new(),
        )
        .await?;
        assert_eq!(results.order, vec![post_id]);
        assert_eq!(
            results.matches.get(&post_id),
            Some(&vec!["deploy".to_owned()])
        );
        assert_eq!(users.len(), 1);
        assert_eq!(users[0].id, missing_uid);
        assert_eq!(mock.requests.load(Ordering::SeqCst), 2);
        Ok(())
    }

    #[tokio::test]
    async fn load_search_files_resolves_missing_uploaders() -> Result<(), Box<dyn std::error::Error>>
    {
        let team_id = Uuid::from_u128(200);
        let uploader_id = Uuid::from_u128(201);
        let files_body = format!(
            r#"{{"order":["f1"],"file_infos":{{"f1":{{"id":"f1","name":"spec.pdf","extension":"pdf","user_id":"{uploader_id}","create_at":1700000000000}}}},"has_limitation":false}}"#
        );
        let users_body = format!(r#"[{{"id":"{uploader_id}","username":"carol"}}]"#);
        let mock = spawn_mock_api(vec![
            http_json_response("200 OK", &files_body),
            http_json_response("200 OK", &users_body),
        ])?;

        let (results, users) = load_search_files(
            &mock.api,
            &mock.sub,
            team_id,
            SearchQueryParams::new("spec"),
            &HashSet::new(),
        )
        .await?;
        assert_eq!(results.order, vec!["f1"]);
        assert_eq!(users.len(), 1);
        assert_eq!(users[0].id, uploader_id);
        assert_eq!(mock.requests.load(Ordering::SeqCst), 2);
        Ok(())
    }

    #[test]
    fn collect_missing_author_ids_includes_acknowledger_user_ids() -> Result<(), serde_json::Error>
    {
        let post_id = Uuid::from_u128(50);
        let author = Uuid::from_u128(51);
        let unknown_acker = Uuid::from_u128(52);
        let known_acker = Uuid::from_u128(53);
        let list: kerm_chat_api::models::post::PostList = serde_json::from_value(
            serde_json::json!({
                "order": [post_id],
                "posts": {
                    post_id.to_string(): {
                        "id": post_id,
                        "channel_id": Uuid::from_u128(1),
                        "user_id": author,
                        "message": "please ack",
                        "create_at": 1_700_000_000_000_u64,
                        "metadata": {
                            "acknowledgements": [
                                { "user_id": unknown_acker, "post_id": post_id, "acknowledged_at": 10 },
                                { "user_id": known_acker, "post_id": post_id, "acknowledged_at": 20 }
                            ]
                        }
                    }
                }
            }),
        )?;

        let known = HashSet::from([author, known_acker]);
        assert_eq!(
            collect_missing_author_ids(&list, &known),
            vec![unknown_acker]
        );
        Ok(())
    }

    #[tokio::test]
    async fn acknowledge_unacknowledge_and_send_post_with_priority_loaders()
    -> Result<(), Box<dyn std::error::Error>> {
        use kerm_chat_api::{PostPriority, PostPriorityLevel};

        let ch_id = Uuid::from_u128(60);
        let user_id = Uuid::from_u128(61);
        let post_id = Uuid::from_u128(62);
        let post_resp = http_json_response(
            "200 OK",
            &format!(
                r#"{{"id":"{post_id}","channel_id":"{ch_id}","user_id":"{user_id}","message":"urgent","create_at":1700000000000}}"#
            ),
        );
        let ack_resp = http_json_response(
            "200 OK",
            &format!(
                r#"{{"user_id":"{user_id}","post_id":"{post_id}","acknowledged_at":1700000001000}}"#
            ),
        );
        let ok_resp = http_json_response("200 OK", r#"{"status":"OK"}"#);
        let mock = spawn_mock_api(vec![post_resp, ack_resp, ok_resp])?;

        let sent = super::send_post(
            &mock.api,
            &mock.sub,
            ch_id,
            "urgent".to_owned(),
            Some(PostPriority {
                priority: PostPriorityLevel::Urgent,
                requested_ack: true,
                persistent_notifications: true,
            }),
        )
        .await?;
        assert_eq!(sent.id, post_id);

        let ack = super::acknowledge_post(&mock.api, &mock.sub, user_id, post_id).await?;
        assert_eq!(ack.acknowledged_at, 1_700_000_001_000);

        super::unacknowledge_post(&mock.api, &mock.sub, user_id, post_id).await?;
        assert_eq!(mock.requests.load(Ordering::SeqCst), 3);
        Ok(())
    }

    #[tokio::test]
    async fn forward_post_to_existing_channel_loader() -> Result<(), Box<dyn std::error::Error>> {
        let ch_id = Uuid::from_u128(70);
        let me_id = Uuid::from_u128(72);
        let post_1 = Uuid::from_u128(74);
        let body = format!(
            r#"{{"id":"{post_1}","channel_id":"{ch_id}","user_id":"{me_id}","message":"FYI\n\nhttps://acme.kchat.infomaniak.com/acme/pl/1","create_at":1700000000000}}"#
        );
        let mock = spawn_mock_api(vec![http_json_response("200 OK", &body)])?;

        let outcome = super::forward_post(
            &mock.api,
            &mock.sub,
            super::ForwardPostDestination::Channel(ch_id),
            "FYI\n\nhttps://acme.kchat.infomaniak.com/acme/pl/1".to_owned(),
        )
        .await?;
        assert_eq!(outcome.channel_id, ch_id);
        assert!(outcome.created_dm.is_none());
        assert_eq!(outcome.post.id, post_1);
        assert_eq!(mock.requests.load(Ordering::SeqCst), 1);
        Ok(())
    }

    #[tokio::test]
    async fn forward_post_to_new_dm_creates_channel_and_propagates_errors()
    -> Result<(), Box<dyn std::error::Error>> {
        let dm_id = Uuid::from_u128(71);
        let me_id = Uuid::from_u128(72);
        let peer_id = Uuid::from_u128(73);
        let post_2 = Uuid::from_u128(75);
        let dm_resp = http_json_response(
            "200 OK",
            &format!(
                r#"{{"id":"{dm_id}","type":"D","display_name":"","name":"{me_id}__{peer_id}"}}"#
            ),
        );
        let post_resp = http_json_response(
            "200 OK",
            &format!(
                r#"{{"id":"{post_2}","channel_id":"{dm_id}","user_id":"{me_id}","message":"https://acme.kchat.infomaniak.com/acme/pl/1","create_at":1700000000001}}"#
            ),
        );
        let err_resp = http_json_response(
            "403 Forbidden",
            r#"{"id":"api.context.permissions.app_error","message":"forbidden"}"#,
        );
        let mock = spawn_mock_api(vec![dm_resp, post_resp, err_resp])?;

        let outcome = super::forward_post(
            &mock.api,
            &mock.sub,
            super::ForwardPostDestination::NewDm { me_id, peer_id },
            "https://acme.kchat.infomaniak.com/acme/pl/1".to_owned(),
        )
        .await?;
        assert_eq!(outcome.channel_id, dm_id);
        assert_eq!(outcome.created_dm.as_ref().map(|c| c.id), Some(dm_id));
        assert_eq!(outcome.post.id, post_2);

        let err = super::forward_post(
            &mock.api,
            &mock.sub,
            super::ForwardPostDestination::NewDm { me_id, peer_id },
            "https://acme.kchat.infomaniak.com/acme/pl/1".to_owned(),
        )
        .await
        .err();
        assert!(matches!(
            err.map(|e| e.reason),
            Some(LoadErrorReason::Forbidden(_))
        ));
        assert_eq!(mock.requests.load(Ordering::SeqCst), 3);
        Ok(())
    }

    #[tokio::test]
    async fn move_thread_loader_delegates_to_move_endpoint_and_propagates_errors()
    -> Result<(), Box<dyn std::error::Error>> {
        let post_id = Uuid::from_u128(80);
        let target_channel_id = Uuid::from_u128(81);
        let ok_resp = http_json_response("200 OK", r#"{"status":"OK"}"#);
        let err_resp = http_json_response(
            "403 Forbidden",
            r#"{"id":"api.context.permissions.app_error","message":"forbidden"}"#,
        );
        let mock = spawn_mock_api(vec![ok_resp, err_resp])?;

        super::move_thread(&mock.api, &mock.sub, post_id, target_channel_id).await?;
        let raw_request = mock.recorded.recv()?;
        assert!(
            raw_request.starts_with(&format!("POST /api/v4/posts/{post_id}/move HTTP/1.1")),
            "unexpected request line: {raw_request}"
        );
        assert!(
            raw_request.contains(&format!(r#""channel_id":"{target_channel_id}""#)),
            "missing target channel_id in request body: {raw_request}"
        );

        let err = super::move_thread(&mock.api, &mock.sub, post_id, target_channel_id)
            .await
            .err();
        assert!(matches!(
            err.map(|e| e.reason),
            Some(LoadErrorReason::Forbidden(_))
        ));
        assert_eq!(mock.requests.load(Ordering::SeqCst), 2);
        Ok(())
    }
}
