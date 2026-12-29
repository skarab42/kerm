//! Deterministic loopback HTTP tests for post edit-history, restore-version, and post-info
//! endpoints on `ChatClient`.

#[path = "support/http.rs"]
mod http_harness;

use http_harness::{http_json_response, make_client, spawn_single_response_server};
use kerm_chat_api::{ApiError, Subdomain};
use uuid::Uuid;

const SAMPLE_CHANNEL_ID: Uuid = Uuid::from_u128(0x2001);
const SAMPLE_USER_ID: Uuid = Uuid::from_u128(0x3001);

fn sample_post_json(id: Uuid, original_id: Option<Uuid>, message: &str, edit_at: u64) -> String {
    let orig = original_id.map_or_else(String::new, |u| u.to_string());
    format!(
        r#"{{"id":"{id}","channel_id":"{SAMPLE_CHANNEL_ID}","user_id":"{SAMPLE_USER_ID}","original_id":"{orig}","message":"{message}","create_at":1765026000000,"edit_at":{edit_at}}}"#
    )
}

#[tokio::test]
async fn get_post_edit_history_decodes_revisions_and_empty_variants()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let post_id = Uuid::from_u128(0x1001);
    let rev_id = Uuid::from_u128(0x1002);

    let live = sample_post_json(post_id, None, "current", 1_765_026_120_000);
    let old = sample_post_json(rev_id, Some(post_id), "initial", 0);
    let body = format!("[{live},{old}]");
    let (url, rx) = spawn_single_response_server(http_json_response("200 OK", &body))?;
    let revisions = make_client(url)?
        .get_post_edit_history(&sub, post_id)
        .await?;
    assert_eq!(revisions.len(), 2);
    assert_eq!(revisions[0].id, post_id);
    assert_eq!(revisions[0].original_id, None);
    assert_eq!(revisions[0].message, "current");
    assert_eq!(revisions[1].id, rev_id);
    assert_eq!(revisions[1].original_id, Some(post_id));
    assert_eq!(revisions[1].message, "initial");
    assert_eq!(
        rx.recv()?.request_line,
        format!("GET /api/v4/posts/{post_id}/edit_history HTTP/1.1")
    );

    // Empty array `[]` and PHP `null` both decode to an empty Vec.
    for empty_payload in ["[]", "null"] {
        let (url, _) = spawn_single_response_server(http_json_response("200 OK", empty_payload))?;
        assert!(
            make_client(url)?
                .get_post_edit_history(&sub, post_id)
                .await?
                .is_empty()
        );
    }
    Ok(())
}

#[tokio::test]
async fn get_post_edit_history_rejects_non_array_and_propagates_forbidden()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let post_id = Uuid::from_u128(0x1001);

    let (url, _) = spawn_single_response_server(http_json_response("200 OK", r#"{"bad":true}"#))?;
    let err = make_client(url)?
        .get_post_edit_history(&sub, post_id)
        .await
        .err();
    assert!(matches!(err, Some(ApiError::Decode(_))));

    let forbidden =
        r#"{"id":"api.context.permissions.app_error","message":"No edit history access"}"#;
    let (url, _) = spawn_single_response_server(http_json_response("403 Forbidden", forbidden))?;
    let err = make_client(url)?
        .get_post_edit_history(&sub, post_id)
        .await
        .err();
    assert!(matches!(
        err,
        Some(ApiError::Forbidden {
            code: Some(ref c),
            reason: Some(ref r),
        }) if c == "api.context.permissions.app_error" && r == "No edit history access"
    ));
    Ok(())
}

#[tokio::test]
async fn restore_post_version_sends_connection_id_header_when_socket_id_set()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let post_id = Uuid::from_u128(0x4001);
    let version_id = Uuid::from_u128(0x4002);
    let body = sample_post_json(post_id, None, "restored text", 1_765_026_300_000);

    // With socket_id set: both `connection-id` and `x-socket-id` must be sent.
    let (url, rx) = spawn_single_response_server(http_json_response("200 OK", &body))?;
    let client = make_client(url)?;
    client.set_socket_id(Some("9988.7766"));
    let restored = client
        .restore_post_version(&sub, post_id, version_id)
        .await?;
    assert_eq!(restored.id, post_id);
    assert_eq!(restored.message, "restored text");
    assert_eq!(restored.edit_at, Some(1_765_026_300_000));

    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        format!("POST /api/v4/posts/{post_id}/restore/{version_id} HTTP/1.1")
    );
    assert!(req.headers.contains("connection-id: 9988.7766"));
    assert!(req.headers.contains("x-socket-id: 9988.7766"));
    assert_eq!(req.body, "");

    // Without socket_id: neither header is sent.
    let (url, rx) = spawn_single_response_server(http_json_response("200 OK", &body))?;
    let client = make_client(url)?;
    let _ = client
        .restore_post_version(&sub, post_id, version_id)
        .await?;
    let req = rx.recv()?;
    assert!(!req.headers.contains("connection-id:"));
    assert!(!req.headers.contains("x-socket-id:"));
    Ok(())
}

#[tokio::test]
async fn restore_post_version_propagates_forbidden_and_not_found()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let post_id = Uuid::from_u128(0x5001);
    let version_id = Uuid::from_u128(0x5002);

    let (url, _) = spawn_single_response_server(http_json_response(
        "403 Forbidden",
        r#"{"id":"api.post.restore.forbidden","message":"Cannot restore"}"#,
    ))?;
    let err = make_client(url)?
        .restore_post_version(&sub, post_id, version_id)
        .await
        .err();
    assert!(matches!(err, Some(ApiError::Forbidden { .. })));

    let (url, _) = spawn_single_response_server(http_json_response(
        "404 Not Found",
        r#"{"id":"api.post.restore.not_found","message":"Version not found"}"#,
    ))?;
    let err = make_client(url)?
        .restore_post_version(&sub, post_id, version_id)
        .await
        .err();
    assert!(matches!(
        err,
        Some(ApiError::HttpStatus { status: 404, .. })
    ));
    Ok(())
}

#[tokio::test]
async fn get_post_info_fetches_expected_path_and_decodes_post()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let post_id = Uuid::from_u128(0x6001);
    let body = sample_post_json(post_id, None, "info body", 1_765_026_400_000);

    let (url, rx) = spawn_single_response_server(http_json_response("200 OK", &body))?;
    let info = make_client(url)?.get_post_info(&sub, post_id).await?;
    assert_eq!(info.id, post_id);
    assert_eq!(info.message, "info body");
    assert_eq!(info.edit_at, Some(1_765_026_400_000));
    assert_eq!(
        rx.recv()?.request_line,
        format!("GET /api/v4/posts/{post_id}/info HTTP/1.1")
    );
    Ok(())
}
