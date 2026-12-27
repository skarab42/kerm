use std::{
    io::Write,
    net::{Shutdown, TcpListener},
    sync::{Arc, Mutex, atomic::Ordering},
    thread,
};

use kerm_chat_api::{BearerToken, ChatClient, HostResolver, Subdomain, Url};
use uuid::Uuid;

use super::{BrowseChannelsQuery, browse_team_channels};
use crate::{
    channel_lifecycle::BrowseChannelFilter,
    loader::tests::{http_json_response, read_http_request, spawn_mock_api},
};

fn channel_json(id: Uuid, team_id: Uuid, kind: &str, name: &str, delete_at: u64) -> String {
    format!(
        r#"{{"id":"{id}","team_id":"{team_id}","type":"{kind}","display_name":"{name}","name":"{name}","delete_at":{delete_at}}}"#
    )
}

#[tokio::test]
async fn browse_team_channels_public_empty_query_lists_public_channels()
-> Result<(), Box<dyn std::error::Error>> {
    let team_id = Uuid::from_u128(1001);
    let ch_id = Uuid::from_u128(1002);
    let body = format!("[{}]", channel_json(ch_id, team_id, "O", "general", 0));
    let mock = spawn_mock_api(vec![http_json_response("200 OK", &body)])?;

    let channels = browse_team_channels(
        &mock.api,
        &mock.sub,
        BrowseChannelsQuery {
            team_id,
            filter: BrowseChannelFilter::Public,
            query: "   ",
            page: 0,
            per_page: 50,
        },
    )
    .await?;

    assert_eq!(channels.len(), 1);
    assert_eq!(channels[0].id, ch_id);
    assert_eq!(mock.requests.load(Ordering::SeqCst), 1);
    let req = mock.recorded.recv()?;
    assert!(req.starts_with(&format!(
        "GET /api/v4/teams/{team_id}/channels?page=0&per_page=50 "
    )));
    assert!(!req.contains("/api/v4/channels/search"));
    Ok(())
}

#[tokio::test]
async fn browse_team_channels_private_empty_query_filters_member_channels()
-> Result<(), Box<dyn std::error::Error>> {
    let team_id = Uuid::from_u128(1010);
    let pub_id = Uuid::from_u128(1011);
    let priv_id = Uuid::from_u128(1012);
    let archived_priv_id = Uuid::from_u128(1013);
    let dm_id = Uuid::from_u128(1014);
    let gm_id = Uuid::from_u128(1015);
    let body = format!(
        "[{},{},{},{},{}]",
        channel_json(pub_id, team_id, "O", "general", 0),
        channel_json(priv_id, team_id, "P", "secret-ops", 0),
        channel_json(
            archived_priv_id,
            team_id,
            "P",
            "old-secret",
            1_700_000_000_000
        ),
        channel_json(dm_id, team_id, "D", "u1__u2", 0),
        channel_json(gm_id, team_id, "G", "gm-hash", 0),
    );
    let mock = spawn_mock_api(vec![http_json_response("200 OK", &body)])?;

    let channels = browse_team_channels(
        &mock.api,
        &mock.sub,
        BrowseChannelsQuery {
            team_id,
            filter: BrowseChannelFilter::Private,
            query: "",
            page: 0,
            per_page: 50,
        },
    )
    .await?;

    let ids: Vec<Uuid> = channels.iter().map(|c| c.id).collect();
    assert_eq!(ids, vec![priv_id]);
    assert_eq!(mock.requests.load(Ordering::SeqCst), 1);
    let req = mock.recorded.recv()?;
    assert!(req.starts_with(&format!("GET /api/v4/users/me/teams/{team_id}/channels ")));
    assert!(!req.contains("/api/v4/channels/search"));
    Ok(())
}

#[tokio::test]
async fn browse_team_channels_archived_empty_query_lists_deleted_channels()
-> Result<(), Box<dyn std::error::Error>> {
    let team_id = Uuid::from_u128(1020);
    let archived_id = Uuid::from_u128(1021);
    let body = format!(
        "[{}]",
        channel_json(archived_id, team_id, "O", "retired", 1_700_000_000_000)
    );
    let mock = spawn_mock_api(vec![http_json_response("200 OK", &body)])?;

    let channels = browse_team_channels(
        &mock.api,
        &mock.sub,
        BrowseChannelsQuery {
            team_id,
            filter: BrowseChannelFilter::Archived,
            query: "\t ",
            page: 1,
            per_page: 25,
        },
    )
    .await?;

    assert_eq!(channels.len(), 1);
    assert_eq!(channels[0].id, archived_id);
    assert!(channels[0].is_archived());
    assert_eq!(mock.requests.load(Ordering::SeqCst), 1);
    let req = mock.recorded.recv()?;
    assert!(req.starts_with(&format!(
        "GET /api/v4/teams/{team_id}/channels/deleted?page=1&per_page=25 "
    )));
    assert!(!req.contains("/api/v4/channels/search"));
    Ok(())
}

struct TwoRouteMock {
    api: ChatClient,
    sub: Subdomain,
    recorded: Arc<Mutex<Vec<String>>>,
}

fn spawn_two_route_mock(
    first: (String, String),
    second: (String, String),
) -> Result<TwoRouteMock, Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let recorded = Arc::new(Mutex::new(Vec::new()));
    let recorded_bg = Arc::clone(&recorded);

    thread::spawn(move || {
        for _ in 0..2 {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let Ok(raw) = read_http_request(&mut stream) else {
                return;
            };
            let line = raw.lines().next().unwrap_or_default();
            let route = line
                .split_whitespace()
                .take(2)
                .collect::<Vec<_>>()
                .join(" ");
            if let Ok(mut guard) = recorded_bg.lock() {
                guard.push(route.clone());
            }
            let resp = if route == first.0 {
                http_json_response("200 OK", &first.1)
            } else if route == second.0 {
                http_json_response("200 OK", &second.1)
            } else {
                http_json_response("422 Unprocessable Entity", r#"{"message":"unexpected"}"#)
            };
            if stream.write_all(resp.as_bytes()).is_ok() {
                drop(stream.flush());
                drop(stream.shutdown(Shutdown::Write));
            }
        }
    });

    let url = Url::parse(&format!("http://{addr}"))?;
    let token = BearerToken::parse("ik_loader_test_token")?;
    let api = ChatClient::with_resolver(&token, HostResolver::with_overrides(url.clone(), url))?;
    Ok(TwoRouteMock {
        api,
        sub: Subdomain::parse("acme")?,
        recorded,
    })
}

#[tokio::test]
async fn browse_team_channels_all_empty_query_merges_dedupes_and_filters()
-> Result<(), Box<dyn std::error::Error>> {
    let team_id = Uuid::from_u128(1030);
    let (shared_pub, unjoined_pub, priv_ch) = (
        Uuid::from_u128(1031),
        Uuid::from_u128(1032),
        Uuid::from_u128(1033),
    );
    let old_id = Uuid::from_u128(1036);
    let public_body = format!(
        "[{},{},{}]",
        channel_json(shared_pub, team_id, "O", "general", 0),
        channel_json(unjoined_pub, team_id, "O", "random", 0),
        channel_json(old_id, team_id, "O", "old", 1_700_000_000_000),
    );
    let member_body = format!(
        "[{},{},{},{}]",
        channel_json(shared_pub, team_id, "O", "general", 0),
        channel_json(priv_ch, team_id, "P", "ops", 0),
        channel_json(Uuid::from_u128(1034), team_id, "D", "a__b", 0),
        channel_json(Uuid::from_u128(1035), team_id, "G", "gm", 0),
    );
    let public_path = format!("GET /api/v4/teams/{team_id}/channels?page=0&per_page=50");
    let member_path = format!("GET /api/v4/users/me/teams/{team_id}/channels");
    let mock = spawn_two_route_mock(
        (public_path.clone(), public_body),
        (member_path.clone(), member_body),
    )?;
    let query = BrowseChannelsQuery {
        team_id,
        filter: BrowseChannelFilter::All,
        query: "",
        page: 0,
        per_page: 50,
    };
    let channels = browse_team_channels(&mock.api, &mock.sub, query).await?;
    let ids: Vec<Uuid> = channels.iter().map(|c| c.id).collect();
    assert_eq!(ids, vec![shared_pub, unjoined_pub, priv_ch]);
    let seen = mock
        .recorded
        .lock()
        .map(|g| g.clone())
        .map_err(|_| "mutex poisoned")?;
    assert_eq!(seen.len(), 2);
    assert!(seen.contains(&public_path) && seen.contains(&member_path));
    assert!(seen.iter().all(|r| !r.contains("/api/v4/channels/search")));
    Ok(())
}

#[tokio::test]
async fn browse_team_channels_non_empty_query_posts_to_search_channels()
-> Result<(), Box<dyn std::error::Error>> {
    let team_id = Uuid::from_u128(1040);
    let ch_id = Uuid::from_u128(1041);
    let body = format!("[{}]", channel_json(ch_id, team_id, "P", "infra-ops", 0));
    let mock = spawn_mock_api(vec![http_json_response("200 OK", &body)])?;

    let channels = browse_team_channels(
        &mock.api,
        &mock.sub,
        BrowseChannelsQuery {
            team_id,
            filter: BrowseChannelFilter::Private,
            query: "  infra  ",
            page: 0,
            per_page: 50,
        },
    )
    .await?;

    assert_eq!(channels.len(), 1);
    assert_eq!(channels[0].id, ch_id);
    assert_eq!(mock.requests.load(Ordering::SeqCst), 1);

    let raw = mock.recorded.recv()?;
    assert!(raw.starts_with("POST /api/v4/channels/search "));
    let (_, body_part) = raw.split_once("\r\n\r\n").ok_or("missing HTTP body")?;
    let payload: serde_json::Value = serde_json::from_str(body_part)?;
    assert_eq!(payload["term"], "infra");
    assert_eq!(payload["team_ids"], serde_json::json!([team_id]));
    assert_eq!(payload["private"], true);
    assert_eq!(payload["page"], 0);
    assert_eq!(payload["per_page"], 50);
    Ok(())
}
