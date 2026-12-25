use std::{
    collections::{HashMap, HashSet},
    io::Write,
    net::{Shutdown, TcpListener},
    sync::{Arc, Mutex},
    thread,
};

use kerm_chat_api::{
    BearerToken, ChatClient, HostResolver, Subdomain, Url, models::channel::ChannelType,
};
use uuid::Uuid;

use super::{
    add_channel_member, cancel_pending_guest_invite, load_channel_info_snapshot,
    load_channel_members_page, remove_channel_member, set_channel_member_admin,
};
use crate::loader::{LoadErrorKind, LoadErrorReason, tests::read_http_request};

fn http_json(status: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

struct RoutedMock {
    api: ChatClient,
    sub: Subdomain,
    seen: Arc<Mutex<Vec<String>>>,
}

fn spawn_routed_mock(
    routes: HashMap<String, String>,
    expected_requests: usize,
) -> Result<RoutedMock, Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_bg = Arc::clone(&seen);
    thread::spawn(move || {
        for _ in 0..expected_requests {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let Ok(raw) = read_http_request(&mut stream) else {
                return;
            };
            let request_line = raw.lines().next().unwrap_or_default().to_owned();
            let key = request_line
                .split_whitespace()
                .take(2)
                .collect::<Vec<_>>()
                .join(" ");
            if let Ok(mut guard) = seen_bg.lock() {
                guard.push(key.clone());
            }
            let resp = routes.get(&key).cloned().unwrap_or_else(|| {
                http_json(
                    "404 Not Found",
                    &format!(r#"{{"message":"no mock route for {key}"}}"#),
                )
            });
            if stream.write_all(resp.as_bytes()).is_ok() {
                drop(stream.flush());
                drop(stream.shutdown(Shutdown::Write));
            }
        }
    });
    let url = Url::parse(&format!("http://{addr}"))?;
    let token = BearerToken::parse("ik_channel_info_test_token")?;
    let api = ChatClient::with_resolver(&token, HostResolver::with_overrides(url.clone(), url))?;
    let sub = Subdomain::parse("acme")?;
    Ok(RoutedMock { api, sub, seen })
}

fn full_snapshot_routes(ch_id: Uuid, admin_id: Uuid, guest_id: Uuid) -> HashMap<String, String> {
    HashMap::from([
        (
            format!("GET /api/v4/channels/{ch_id}/stats"),
            http_json(
                "200 OK",
                &format!(
                    r#"{{"channel_id":"{ch_id}","member_count":2,"guest_count":1,"pinnedpost_count":3,"files_count":7}}"#
                ),
            ),
        ),
        (
            format!("GET /api/v4/channels/{ch_id}/members?page=0&per_page=60"),
            http_json(
                "200 OK",
                &format!(
                    r#"[{{"channel_id":"{ch_id}","user_id":"{admin_id}","roles":"channel_user channel_admin","scheme_admin":true}},{{"channel_id":"{ch_id}","user_id":"{guest_id}","roles":"channel_user","scheme_guest":false}}]"#
                ),
            ),
        ),
        (
            format!("GET /api/v4/channels/{ch_id}/groups"),
            http_json(
                "200 OK",
                r#"[{"id":"grp-1","name":"platform","display_name":"Platform","member_count":5}]"#,
            ),
        ),
        (
            format!("GET /api/v4/channels/{ch_id}/members/list_guest"),
            http_json(
                "200 OK",
                &format!(r#"[{{"id":"{guest_id}","username":"ext_guest"}}]"#),
            ),
        ),
        (
            format!("GET /api/v4/channels/{ch_id}/members/pending_guest"),
            http_json(
                "200 OK",
                r#"[{"id":"inv-1","email":"pending@example.com","first_name":"Pat"}]"#,
            ),
        ),
        (
            "POST /api/v4/users/ids".to_owned(),
            http_json(
                "200 OK",
                &format!(r#"[{{"id":"{admin_id}","username":"alice","nickname":"Alice"}}]"#),
            ),
        ),
    ])
}

#[tokio::test]
async fn load_channel_info_snapshot_hydrates_members_groups_guests_and_pending()
-> Result<(), Box<dyn std::error::Error>> {
    let (ch_id, admin_id, guest_id) =
        (Uuid::from_u128(1), Uuid::from_u128(10), Uuid::from_u128(20));
    let mock = spawn_routed_mock(full_snapshot_routes(ch_id, admin_id, guest_id), 6)?;
    let snap =
        load_channel_info_snapshot(&mock.api, &mock.sub, ch_id, ChannelType::Public, false).await?;

    assert_eq!(snap.channel_id, ch_id);
    assert_eq!(snap.stats.member_count, 2);
    assert_eq!(snap.stats.files_count, 7);
    assert_eq!(snap.members.len(), 2);
    assert!(!snap.members_has_more);
    assert_eq!(snap.groups.len(), 1);
    assert_eq!(snap.pending_guests.len(), 1);

    let admin = snap.members.iter().find(|m| m.user_id() == admin_id);
    assert!(admin.is_some_and(|m| m.is_admin() && !m.is_guest && m.display_label() == "Alice"));
    let guest = snap.members.iter().find(|m| m.user_id() == guest_id);
    assert!(
        guest.is_some_and(|m| !m.is_admin() && m.is_guest && m.username() == Some("ext_guest"))
    );
    Ok(())
}

#[tokio::test]
async fn load_channel_info_snapshot_degrades_gracefully_on_403_and_404_optional_endpoints()
-> Result<(), Box<dyn std::error::Error>> {
    let (ch_id, u1) = (Uuid::from_u128(2), Uuid::from_u128(11));
    let forbidden = http_json(
        "403 Forbidden",
        r#"{"id":"api.context.permissions.app_error","message":"forbidden"}"#,
    );
    let routes = HashMap::from([
        (
            format!("GET /api/v4/channels/{ch_id}/stats"),
            http_json(
                "200 OK",
                &format!(r#"{{"channel_id":"{ch_id}","member_count":1}}"#),
            ),
        ),
        (
            format!("GET /api/v4/channels/{ch_id}/members?page=0&per_page=60"),
            http_json(
                "200 OK",
                &format!(r#"[{{"channel_id":"{ch_id}","user_id":"{u1}","roles":"channel_user"}}]"#),
            ),
        ),
        (
            format!("GET /api/v4/channels/{ch_id}/groups"),
            forbidden.clone(),
        ),
        (
            format!("GET /api/v4/channels/{ch_id}/members/list_guest"),
            http_json("404 Not Found", r#"{"message":"not available on plan"}"#),
        ),
        (
            format!("GET /api/v4/channels/{ch_id}/members/pending_guest"),
            forbidden,
        ),
        (
            "POST /api/v4/users/ids".to_owned(),
            http_json("200 OK", &format!(r#"[{{"id":"{u1}","username":"bob"}}]"#)),
        ),
    ]);

    let mock = spawn_routed_mock(routes, 6)?;
    let snap = load_channel_info_snapshot(&mock.api, &mock.sub, ch_id, ChannelType::Private, false)
        .await?;

    assert_eq!(snap.members.len(), 1);
    assert_eq!(snap.groups.len(), 0);
    assert_eq!(snap.pending_guests.len(), 0);
    Ok(())
}

#[tokio::test]
async fn load_channel_info_snapshot_skips_extras_for_dm() -> Result<(), Box<dyn std::error::Error>>
{
    let (ch_id, u1) = (Uuid::from_u128(3), Uuid::from_u128(12));
    let dm_routes = HashMap::from([
        (
            format!("GET /api/v4/channels/{ch_id}/stats"),
            http_json(
                "200 OK",
                &format!(r#"{{"channel_id":"{ch_id}","member_count":2}}"#),
            ),
        ),
        (
            format!("GET /api/v4/channels/{ch_id}/members?page=0&per_page=60"),
            http_json(
                "200 OK",
                &format!(r#"[{{"channel_id":"{ch_id}","user_id":"{u1}","roles":"channel_user"}}]"#),
            ),
        ),
        (
            "POST /api/v4/users/ids".to_owned(),
            http_json(
                "200 OK",
                &format!(r#"[{{"id":"{u1}","username":"carol"}}]"#),
            ),
        ),
    ]);

    let mock = spawn_routed_mock(dm_routes, 3)?;
    let snap =
        load_channel_info_snapshot(&mock.api, &mock.sub, ch_id, ChannelType::Direct, false).await?;
    assert_eq!(snap.members.len(), 1);
    assert_eq!(snap.groups.len(), 0);
    assert_eq!(snap.pending_guests.len(), 0);
    let seen = mock.seen.lock().map_or_default(|g| g.clone());
    assert_eq!(seen.len(), 3);
    assert!(
        !seen
            .iter()
            .any(|r| r.contains("pending_guest") || r.contains("/groups"))
    );
    Ok(())
}

#[tokio::test]
async fn load_channel_info_snapshot_propagates_core_stats_failure()
-> Result<(), Box<dyn std::error::Error>> {
    let ch_id = Uuid::from_u128(4);
    let routes = HashMap::from([
        (
            format!("GET /api/v4/channels/{ch_id}/stats"),
            http_json(
                "403 Forbidden",
                r#"{"id":"api.context.permissions.app_error","message":"no access"}"#,
            ),
        ),
        (
            format!("GET /api/v4/channels/{ch_id}/members?page=0&per_page=60"),
            http_json("200 OK", "[]"),
        ),
    ]);

    let mock = spawn_routed_mock(routes, 2)?;
    let err = load_channel_info_snapshot(&mock.api, &mock.sub, ch_id, ChannelType::Direct, false)
        .await
        .err();
    assert!(matches!(
        err,
        Some(e) if e.kind == LoadErrorKind::Forbidden
            && matches!(e.reason, LoadErrorReason::Forbidden(_))
    ));
    Ok(())
}

#[tokio::test]
async fn load_channel_members_page_and_member_mutations_hit_expected_endpoints()
-> Result<(), Box<dyn std::error::Error>> {
    let (ch_id, u1) = (Uuid::from_u128(5), Uuid::from_u128(50));
    let ok = http_json("200 OK", r#"{"status":"OK"}"#);
    let routes = HashMap::from([
        (
            format!("GET /api/v4/channels/{ch_id}/members?page=1&per_page=60"),
            http_json(
                "200 OK",
                &format!(r#"[{{"channel_id":"{ch_id}","user_id":"{u1}","roles":"channel_user"}}]"#),
            ),
        ),
        (
            "POST /api/v4/users/ids".to_owned(),
            http_json("200 OK", &format!(r#"[{{"id":"{u1}","username":"dave"}}]"#)),
        ),
        (
            format!("POST /api/v4/channels/{ch_id}/members"),
            http_json(
                "201 Created",
                &format!(r#"{{"channel_id":"{ch_id}","user_id":"{u1}","roles":"channel_user"}}"#),
            ),
        ),
        (
            format!("PUT /api/v4/channels/{ch_id}/members/{u1}/schemeRoles"),
            ok.clone(),
        ),
        (
            format!("DELETE /api/v4/channels/{ch_id}/members/{u1}"),
            ok.clone(),
        ),
        ("DELETE /api/v4/teams/invites/email".to_owned(), ok),
    ]);

    let mock = spawn_routed_mock(routes, 6)?;
    let (entries, has_more) =
        load_channel_members_page(&mock.api, &mock.sub, ch_id, 1, &HashSet::from([u1])).await?;
    assert_eq!(entries.len(), 1);
    assert!(entries[0].is_guest);
    assert_eq!(entries[0].username(), Some("dave"));
    assert!(!has_more);

    let added = add_channel_member(&mock.api, &mock.sub, ch_id, u1).await?;
    assert_eq!(added.user_id, u1);
    set_channel_member_admin(&mock.api, &mock.sub, ch_id, u1, true).await?;
    remove_channel_member(&mock.api, &mock.sub, ch_id, u1).await?;
    cancel_pending_guest_invite(&mock.api, &mock.sub, "inv-99").await?;
    Ok(())
}

fn paginated_guest_routes(ch: Uuid, p0: Uuid, p1_guest: Uuid) -> HashMap<String, String> {
    let ok = |body: String| http_json("200 OK", &body);
    let empty = http_json("200 OK", "[]");
    HashMap::from([
        (
            format!("GET /api/v4/channels/{ch}/stats"),
            ok(format!(
                r#"{{"channel_id":"{ch}","member_count":2,"guest_count":1}}"#
            )),
        ),
        (
            format!("GET /api/v4/channels/{ch}/members?page=0&per_page=60"),
            ok(format!(
                r#"[{{"channel_id":"{ch}","user_id":"{p0}","roles":"channel_user"}}]"#
            )),
        ),
        (format!("GET /api/v4/channels/{ch}/groups"), empty.clone()),
        (
            format!("GET /api/v4/channels/{ch}/members/list_guest"),
            ok(format!(
                r#"[{{"id":"{p1_guest}","username":"later_guest"}}]"#
            )),
        ),
        (
            format!("GET /api/v4/channels/{ch}/members/pending_guest"),
            empty,
        ),
        (
            format!("GET /api/v4/channels/{ch}/members?page=1&per_page=60"),
            ok(format!(
                r#"[{{"channel_id":"{ch}","user_id":"{p1_guest}","roles":"channel_user","scheme_guest":false}}]"#
            )),
        ),
        (
            "POST /api/v4/users/ids".to_owned(),
            ok(format!(
                r#"[{{"id":"{p0}","username":"alice"}},{{"id":"{p1_guest}","username":"later_guest"}}]"#
            )),
        ),
    ])
}

#[tokio::test]
async fn snapshot_retains_guest_ids_for_subsequent_paginated_member_pages()
-> Result<(), Box<dyn std::error::Error>> {
    let (ch_id, page0_uid, page1_guest_id) =
        (Uuid::from_u128(6), Uuid::from_u128(60), Uuid::from_u128(61));
    let mock = spawn_routed_mock(paginated_guest_routes(ch_id, page0_uid, page1_guest_id), 8)?;
    let snap =
        load_channel_info_snapshot(&mock.api, &mock.sub, ch_id, ChannelType::Public, false).await?;
    assert!(snap.guest_ids.contains(&page1_guest_id));

    let (page1, has_more) =
        load_channel_members_page(&mock.api, &mock.sub, ch_id, 1, &snap.guest_ids).await?;
    assert!(!has_more);
    assert_eq!(page1.len(), 1);
    assert_eq!(page1[0].user_id(), page1_guest_id);
    assert!(page1[0].is_guest);
    Ok(())
}

#[tokio::test]
async fn load_channel_info_snapshot_skips_pending_guest_endpoint_for_guest_viewer()
-> Result<(), Box<dyn std::error::Error>> {
    let (ch_id, u1) = (Uuid::from_u128(7), Uuid::from_u128(70));
    let routes = HashMap::from([
        (
            format!("GET /api/v4/channels/{ch_id}/stats"),
            http_json(
                "200 OK",
                &format!(r#"{{"channel_id":"{ch_id}","member_count":1}}"#),
            ),
        ),
        (
            format!("GET /api/v4/channels/{ch_id}/members?page=0&per_page=60"),
            http_json(
                "200 OK",
                &format!(r#"[{{"channel_id":"{ch_id}","user_id":"{u1}","roles":"channel_user"}}]"#),
            ),
        ),
        (
            format!("GET /api/v4/channels/{ch_id}/groups"),
            http_json("200 OK", "[]"),
        ),
        (
            format!("GET /api/v4/channels/{ch_id}/members/list_guest"),
            http_json("200 OK", "[]"),
        ),
        (
            "POST /api/v4/users/ids".to_owned(),
            http_json(
                "200 OK",
                &format!(r#"[{{"id":"{u1}","username":"guest_peer"}}]"#),
            ),
        ),
    ]);

    let mock = spawn_routed_mock(routes, 5)?;
    let snap =
        load_channel_info_snapshot(&mock.api, &mock.sub, ch_id, ChannelType::Public, true).await?;
    assert_eq!(snap.pending_guests.len(), 0);
    let seen = mock.seen.lock().map_or_default(|g| g.clone());
    assert_eq!(seen.len(), 5);
    assert!(!seen.iter().any(|r| r.contains("pending_guest")));
    Ok(())
}
