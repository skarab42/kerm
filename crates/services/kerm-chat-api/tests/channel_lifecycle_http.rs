//! Deterministic loopback HTTP tests for `ChatClient` channel lifecycle endpoints.
#![expect(
    clippy::let_underscore_must_use,
    reason = "loopback test servers ignore expected peer disconnects during teardown"
)]

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::mpsc,
    thread,
};

use kerm_chat_api::{
    ApiError, BearerToken, ChatClient, ConvertGroupMessageRequest, CreateChannelRequest,
    HostResolver, PatchChannelRequest, RetryPolicy, SearchChannelsRequest, Subdomain,
    models::channel::ChannelType,
};
use url::Url;
use uuid::Uuid;

struct CapturedRequest {
    request_line: String,
    body: String,
}

fn spawn_single_response_server(
    response: impl Into<String>,
) -> Result<(Url, mpsc::Receiver<CapturedRequest>), std::io::Error> {
    let response = response.into();
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let (tx, rx) = mpsc::channel();

    thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let captured = read_http_request(&mut stream);
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
            let _ = tx.send(captured);
        }
    });

    let url = Url::parse(&format!("http://{addr}")).map_err(std::io::Error::other)?;
    Ok((url, rx))
}

fn http_json_response(status: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

fn read_http_request(stream: &mut std::net::TcpStream) -> CapturedRequest {
    let mut raw = Vec::new();
    let mut buf = [0_u8; 4096];
    let mut header_end = None;
    let mut content_len = 0_usize;

    while let Ok(n) = stream.read(&mut buf) {
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&buf[..n]);
        if header_end.is_none()
            && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
        {
            header_end = Some(pos + 4);
            let header_text = String::from_utf8_lossy(&raw[..pos]);
            content_len = parse_content_length(&header_text);
        }
        if let Some(end) = header_end
            && raw.len() >= end + content_len
        {
            break;
        }
    }

    let split = header_end.unwrap_or(raw.len());
    let header_str = String::from_utf8_lossy(&raw[..split]).into_owned();
    let body = String::from_utf8_lossy(&raw[split..]).into_owned();
    let request_line = header_str.lines().next().unwrap_or_default().to_owned();
    CapturedRequest { request_line, body }
}

fn parse_content_length(headers: &str) -> usize {
    headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("content-length") {
                value.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0)
}

fn make_client(base_url: Url) -> Result<ChatClient, ApiError> {
    let token = BearerToken::parse("ik_test_token_lifecycle")?;
    let resolver = HostResolver::with_overrides(base_url.clone(), base_url);
    Ok(ChatClient::with_resolver(&token, resolver)?.with_retry_policy(RetryPolicy::disabled()))
}

fn sample_channel_json(id: Uuid, team_id: Uuid, kind: &str, name: &str, delete_at: u64) -> String {
    format!(
        r#"{{"id":"{id}","team_id":"{team_id}","type":"{kind}","display_name":"Ops","name":"{name}","purpose":"Platform","header":"Runbooks","delete_at":{delete_at}}}"#
    )
}

#[tokio::test]
async fn create_channel_posts_payload_and_rejects_invalid_inputs()
-> Result<(), Box<dyn std::error::Error>> {
    let team_id = Uuid::from_u128(1);
    let ch_id = Uuid::from_u128(2);
    let body = sample_channel_json(ch_id, team_id, "P", "ops-private", 0);
    let (url, rx) = spawn_single_response_server(http_json_response("201 Created", &body))?;
    let client = make_client(url)?;
    let sub = Subdomain::parse("acme")?;

    let req = CreateChannelRequest {
        team_id,
        name: "ops-private".to_owned(),
        display_name: "Ops".to_owned(),
        purpose: Some("Platform".to_owned()),
        header: Some("Runbooks".to_owned()),
        kind: ChannelType::Private,
    };
    let created = client.create_channel(&sub, &req).await?;
    assert_eq!(created.id, ch_id);
    assert_eq!(created.kind, ChannelType::Private);
    assert!(!created.is_archived());

    let captured = rx.recv()?;
    assert!(captured.request_line.starts_with("POST /api/v4/channels "));
    let sent: serde_json::Value = serde_json::from_str(&captured.body)?;
    assert_eq!(sent["type"], "P");
    assert_eq!(sent["name"], "ops-private");
    assert_eq!(sent["display_name"], "Ops");

    // Validation rejections must short-circuit without touching the network.
    for bad in [
        CreateChannelRequest {
            name: "   ".to_owned(),
            ..req.clone()
        },
        CreateChannelRequest {
            display_name: String::new(),
            ..req.clone()
        },
        CreateChannelRequest {
            kind: ChannelType::Direct,
            ..req.clone()
        },
        CreateChannelRequest {
            kind: ChannelType::Group,
            ..req
        },
    ] {
        let err = client.create_channel(&sub, &bad).await.err();
        assert!(matches!(err, Some(ApiError::InvalidInput { .. })));
    }
    Ok(())
}

#[tokio::test]
async fn list_public_team_channels_sends_pagination_and_decodes_delete_at()
-> Result<(), Box<dyn std::error::Error>> {
    let team_id = Uuid::from_u128(10);
    let active_id = Uuid::from_u128(11);
    let archived_id = Uuid::from_u128(12);
    let body = format!(
        "[{},{}]",
        sample_channel_json(active_id, team_id, "O", "general", 0),
        sample_channel_json(archived_id, team_id, "O", "old-ops", 1_700_000_000_000)
    );
    let (url, rx) = spawn_single_response_server(http_json_response("200 OK", &body))?;
    let client = make_client(url)?;
    let sub = Subdomain::parse("acme")?;

    let channels = client
        .list_public_team_channels(&sub, team_id, 1, 50)
        .await?;
    assert_eq!(channels.len(), 2);
    assert!(!channels[0].is_archived());
    assert!(channels[1].is_archived());
    assert_eq!(channels[1].delete_at, 1_700_000_000_000);

    let captured = rx.recv()?;
    assert!(captured.request_line.starts_with(&format!(
        "GET /api/v4/teams/{team_id}/channels?page=1&per_page=50 "
    )));

    let invalid = client
        .list_public_team_channels(&sub, team_id, 0, 0)
        .await
        .err();
    assert!(matches!(invalid, Some(ApiError::InvalidInput { .. })));
    Ok(())
}

#[tokio::test]
async fn search_channels_tolerates_bare_array_and_wrapped_object()
-> Result<(), Box<dyn std::error::Error>> {
    let team_id = Uuid::from_u128(20);
    let ch_id = Uuid::from_u128(21);
    let ch_json = sample_channel_json(ch_id, team_id, "O", "infra", 0);
    let sub = Subdomain::parse("acme")?;
    let req = SearchChannelsRequest {
        term: "inf".to_owned(),
        team_ids: vec![team_id],
        public: Some(true),
        ..SearchChannelsRequest::default()
    };

    for response_body in [
        format!("[{ch_json}]"),
        format!(r#"{{"channels":[{ch_json}]}}"#),
    ] {
        let (url, rx) = spawn_single_response_server(http_json_response("200 OK", &response_body))?;
        let client = make_client(url)?;
        let found = client.search_channels(&sub, &req).await?;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, ch_id);

        let captured = rx.recv()?;
        assert!(
            captured
                .request_line
                .starts_with("POST /api/v4/channels/search ")
        );
        let sent: serde_json::Value = serde_json::from_str(&captured.body)?;
        assert_eq!(sent["term"], "inf");
        assert_eq!(sent["public"], true);
    }
    Ok(())
}

#[tokio::test]
async fn join_and_patch_channel_endpoints() -> Result<(), Box<dyn std::error::Error>> {
    let team_id = Uuid::from_u128(30);
    let ch_id = Uuid::from_u128(31);
    let user_id = Uuid::from_u128(32);
    let sub = Subdomain::parse("acme")?;

    let member_body = format!(r#"{{"channel_id":"{ch_id}","user_id":"{user_id}","msg_count":0}}"#);
    let (url, rx) = spawn_single_response_server(http_json_response("201 Created", &member_body))?;
    let member = make_client(url)?.join_channel(&sub, ch_id, user_id).await?;
    assert_eq!(member.channel_id, ch_id);
    assert_eq!(member.user_id, user_id);
    let captured = rx.recv()?;
    assert!(
        captured
            .request_line
            .starts_with(&format!("POST /api/v4/channels/{ch_id}/members "))
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&captured.body)?["user_id"],
        user_id.to_string()
    );

    let ch_body = sample_channel_json(ch_id, team_id, "O", "infra-v2", 0);
    let (url, rx) = spawn_single_response_server(http_json_response("200 OK", &ch_body))?;
    let client = make_client(url)?;
    let empty_err = client
        .patch_channel(&sub, ch_id, &PatchChannelRequest::default())
        .await
        .err();
    assert!(matches!(empty_err, Some(ApiError::InvalidInput { .. })));

    let patch = PatchChannelRequest {
        name: Some("infra-v2".to_owned()),
        purpose: Some("Updated".to_owned()),
        ..PatchChannelRequest::default()
    };
    let patched = client.patch_channel(&sub, ch_id, &patch).await?;
    assert_eq!(patched.name, "infra-v2");
    let captured = rx.recv()?;
    assert!(
        captured
            .request_line
            .starts_with(&format!("PUT /api/v4/channels/{ch_id}/patch "))
    );
    Ok(())
}

#[tokio::test]
async fn archive_and_restore_channel_endpoints() -> Result<(), Box<dyn std::error::Error>> {
    let team_id = Uuid::from_u128(30);
    let ch_id = Uuid::from_u128(31);
    let sub = Subdomain::parse("acme")?;
    let ch_body = sample_channel_json(ch_id, team_id, "O", "infra-v2", 0);

    let (url, rx) =
        spawn_single_response_server(http_json_response("200 OK", r#"{"status":"OK"}"#))?;
    make_client(url)?.archive_channel(&sub, ch_id).await?;
    let captured = rx.recv()?;
    assert!(
        captured
            .request_line
            .starts_with(&format!("DELETE /api/v4/channels/{ch_id} "))
    );

    let (url, rx) = spawn_single_response_server(http_json_response("200 OK", &ch_body))?;
    let restored = make_client(url)?.restore_channel(&sub, ch_id).await?;
    assert!(!restored.is_archived());
    let captured = rx.recv()?;
    assert!(
        captured
            .request_line
            .starts_with(&format!("POST /api/v4/channels/{ch_id}/restore "))
    );
    Ok(())
}

#[tokio::test]
async fn update_channel_privacy_sends_exact_privacy_wire_key_and_rejects_dms()
-> Result<(), Box<dyn std::error::Error>> {
    let team_id = Uuid::from_u128(40);
    let ch_id = Uuid::from_u128(41);
    let sub = Subdomain::parse("acme")?;

    for (target, expected_body, expected_kind) in [
        (ChannelType::Private, r#"{"privacy":"P"}"#, "P"),
        (ChannelType::Public, r#"{"privacy":"O"}"#, "O"),
    ] {
        let ch_body = sample_channel_json(ch_id, team_id, expected_kind, "ops", 0);
        let (url, rx) = spawn_single_response_server(http_json_response("200 OK", &ch_body))?;
        let updated = make_client(url)?
            .update_channel_privacy(&sub, ch_id, target)
            .await?;
        assert_eq!(updated.kind, target);
        let captured = rx.recv()?;
        assert!(
            captured
                .request_line
                .starts_with(&format!("PUT /api/v4/channels/{ch_id}/privacy "))
        );
        assert_eq!(captured.body, expected_body);
    }

    let (url, _rx) = spawn_single_response_server(http_json_response("200 OK", "{}"))?;
    let client = make_client(url)?;
    for invalid in [ChannelType::Direct, ChannelType::Group] {
        let err = client
            .update_channel_privacy(&sub, ch_id, invalid)
            .await
            .err();
        assert!(matches!(err, Some(ApiError::InvalidInput { .. })));
    }
    Ok(())
}

#[tokio::test]
async fn channel_lifecycle_surfaces_forbidden_and_conflict_errors()
-> Result<(), Box<dyn std::error::Error>> {
    let team_id = Uuid::from_u128(50);
    let ch_id = Uuid::from_u128(51);
    let sub = Subdomain::parse("acme")?;

    let forbidden = http_json_response(
        "403 Forbidden",
        r#"{"id":"api.context.permissions.app_error","message":"insufficient permissions"}"#,
    );
    let (url, _rx) = spawn_single_response_server(forbidden)?;
    let err = make_client(url)?.archive_channel(&sub, ch_id).await.err();
    assert!(matches!(err, Some(ApiError::Forbidden { .. })));

    let conflict = http_json_response(
        "409 Conflict",
        r#"{"id":"store.sql_channel.save_channel.exists.app_error","message":"slug already exists"}"#,
    );
    let (url, _rx) = spawn_single_response_server(conflict)?;
    let req = CreateChannelRequest {
        team_id,
        name: "general".to_owned(),
        display_name: "General".to_owned(),
        purpose: None,
        header: None,
        kind: ChannelType::Public,
    };
    let err = make_client(url)?.create_channel(&sub, &req).await.err();
    assert!(matches!(
        err,
        Some(ApiError::HttpStatus { status: 409, .. })
    ));
    Ok(())
}

#[tokio::test]
async fn create_group_channel_posts_user_ids_and_validates_bounds()
-> Result<(), Box<dyn std::error::Error>> {
    let ch_id = Uuid::from_u128(60);
    let team_id = Uuid::from_u128(61);
    let ids: Vec<Uuid> = (1..=8).map(Uuid::from_u128).collect();
    let sub = Subdomain::parse("acme")?;
    let body = sample_channel_json(ch_id, team_id, "G", "gm-hash", 0);

    for slice in [&ids[..3], &ids[..8]] {
        let (url, rx) = spawn_single_response_server(http_json_response("201 Created", &body))?;
        let created = make_client(url)?.create_group_channel(&sub, slice).await?;
        assert_eq!(created.id, ch_id);
        assert_eq!(created.kind, ChannelType::Group);

        let captured = rx.recv()?;
        assert!(
            captured
                .request_line
                .starts_with("POST /api/v4/channels/group ")
        );
        let sent: Vec<Uuid> = serde_json::from_str(&captured.body)?;
        assert_eq!(sent, slice);
    }

    let (url, _rx) = spawn_single_response_server(http_json_response("200 OK", "{}"))?;
    let client = make_client(url)?;
    let too_many: Vec<Uuid> = (1..=9).map(Uuid::from_u128).collect();
    let duplicate = [ids[0], ids[1], ids[0]];
    for invalid in [&ids[..0], &ids[..2], &too_many[..], &duplicate[..]] {
        let err = client.create_group_channel(&sub, invalid).await.err();
        assert!(matches!(err, Some(ApiError::InvalidInput { .. })));
    }
    Ok(())
}

#[tokio::test]
async fn search_group_channels_short_circuits_blank_and_decodes_both_shapes()
-> Result<(), Box<dyn std::error::Error>> {
    let team_id = Uuid::from_u128(70);
    let ch_id = Uuid::from_u128(71);
    let sub = Subdomain::parse("acme")?;

    // Blank query must not hit the network.
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let unused_url = Url::parse(&format!("http://{}", listener.local_addr()?))?;
    let blank_found = make_client(unused_url)?
        .search_group_channels(&sub, "   ")
        .await?;
    assert_eq!(blank_found, Vec::new());
    assert!(listener.accept().is_err());

    let ch_json = sample_channel_json(ch_id, team_id, "G", "gm-hash", 0);
    for response_body in [
        format!("[{ch_json}]"),
        format!(r#"{{"channels":[{ch_json}]}}"#),
    ] {
        let (url, rx) = spawn_single_response_server(http_json_response("200 OK", &response_body))?;
        let found = make_client(url)?
            .search_group_channels(&sub, "  alice  ")
            .await?;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, ch_id);

        let captured = rx.recv()?;
        assert!(
            captured
                .request_line
                .starts_with("POST /api/v4/channels/group/search ")
        );
        let sent: serde_json::Value = serde_json::from_str(&captured.body)?;
        assert_eq!(sent, serde_json::json!({ "term": "alice" }));
    }
    Ok(())
}

#[tokio::test]
async fn convert_group_message_sends_query_param_and_body_and_validates_fields()
-> Result<(), Box<dyn std::error::Error>> {
    let ch_id = Uuid::from_u128(80);
    let team_id = Uuid::from_u128(81);
    let sub = Subdomain::parse("acme")?;
    let ch_body = sample_channel_json(ch_id, team_id, "P", "project-alpha", 0);
    let (url, rx) = spawn_single_response_server(http_json_response("200 OK", &ch_body))?;
    let client = make_client(url)?;

    let req = ConvertGroupMessageRequest {
        channel_id: ch_id,
        team_id,
        display_name: "Project Alpha".to_owned(),
        name: "project-alpha".to_owned(),
    };
    let converted = client
        .convert_group_message_to_private_channel(&sub, &req)
        .await?;
    assert_eq!(converted.id, ch_id);
    assert_eq!(converted.kind, ChannelType::Private);

    let captured = rx.recv()?;
    assert!(captured.request_line.starts_with(&format!(
        "POST /api/v4/channels/{ch_id}/convert_to_channel?team_id={team_id} "
    )));
    let sent: serde_json::Value = serde_json::from_str(&captured.body)?;
    assert_eq!(sent["channel_id"], ch_id.to_string());
    assert_eq!(sent["team_id"], team_id.to_string());
    assert_eq!(sent["display_name"], "Project Alpha");
    assert_eq!(sent["name"], "project-alpha");

    for bad in [
        ConvertGroupMessageRequest {
            display_name: "   ".to_owned(),
            ..req.clone()
        },
        ConvertGroupMessageRequest {
            name: String::new(),
            ..req
        },
    ] {
        let err = client
            .convert_group_message_to_private_channel(&sub, &bad)
            .await
            .err();
        assert!(matches!(err, Some(ApiError::InvalidInput { .. })));
    }
    Ok(())
}
