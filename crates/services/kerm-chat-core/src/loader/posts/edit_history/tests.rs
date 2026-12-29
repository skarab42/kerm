use std::sync::atomic::Ordering;

use uuid::Uuid;

use super::{load_post_edit_history, load_post_info, restore_post_version};
use crate::loader::{
    LoadErrorReason,
    tests::{http_json_response, spawn_mock_api},
};

#[tokio::test]
async fn load_post_edit_history_fetches_and_normalizes_revisions()
-> Result<(), Box<dyn std::error::Error>> {
    let post_id = Uuid::from_u128(300);
    let v1_id = Uuid::from_u128(301);
    let ch_id = Uuid::from_u128(10);
    let user_id = Uuid::from_u128(20);
    let body = format!(
        r#"[
            {{"id":"{v1_id}","original_id":"{post_id}","channel_id":"{ch_id}","user_id":"{user_id}","message":"first draft","create_at":1700000001000}},
            {{"id":"{post_id}","channel_id":"{ch_id}","user_id":"{user_id}","message":"final edit","create_at":1700000001000,"edit_at":1700000005000}}
        ]"#
    );
    let mock = spawn_mock_api(vec![http_json_response("200 OK", &body)])?;

    let revisions = load_post_edit_history(&mock.api, &mock.sub, post_id).await?;
    let raw_request = mock.recorded.recv()?;
    assert!(
        raw_request.starts_with(&format!(
            "GET /api/v4/posts/{post_id}/edit_history HTTP/1.1"
        )),
        "unexpected request line: {raw_request}"
    );
    assert_eq!(revisions.len(), 2);
    assert_eq!(revisions[0].id, post_id);
    assert_eq!(revisions[0].version_number, 2);
    assert!(revisions[0].is_current);
    assert_eq!(revisions[0].message, "final edit");
    assert_eq!(revisions[1].id, v1_id);
    assert_eq!(revisions[1].version_number, 1);
    assert!(!revisions[1].is_current);
    assert_eq!(revisions[1].message, "first draft");
    assert_eq!(mock.requests.load(Ordering::SeqCst), 1);
    Ok(())
}

#[tokio::test]
async fn restore_post_version_posts_restore_endpoint_and_maps_403()
-> Result<(), Box<dyn std::error::Error>> {
    let post_id = Uuid::from_u128(310);
    let version_id = Uuid::from_u128(311);
    let ch_id = Uuid::from_u128(10);
    let user_id = Uuid::from_u128(20);
    let ok_body = format!(
        r#"{{"id":"{post_id}","channel_id":"{ch_id}","user_id":"{user_id}","message":"restored body","create_at":1700000001000,"edit_at":1700000009000}}"#
    );
    let err_resp = http_json_response(
        "403 Forbidden",
        r#"{"id":"api.context.permissions.app_error","message":"forbidden"}"#,
    );
    let mock = spawn_mock_api(vec![http_json_response("200 OK", &ok_body), err_resp])?;

    let restored = restore_post_version(&mock.api, &mock.sub, post_id, version_id).await?;
    let raw_request = mock.recorded.recv()?;
    assert!(
        raw_request.starts_with(&format!(
            "POST /api/v4/posts/{post_id}/restore/{version_id} HTTP/1.1"
        )),
        "unexpected request line: {raw_request}"
    );
    assert_eq!(restored.id, post_id);
    assert_eq!(restored.message, "restored body");

    let err = restore_post_version(&mock.api, &mock.sub, post_id, version_id)
        .await
        .err();
    assert!(matches!(
        err.map(|e| e.reason),
        Some(LoadErrorReason::Forbidden(_))
    ));
    assert_eq!(mock.requests.load(Ordering::SeqCst), 2);
    Ok(())
}

#[tokio::test]
async fn load_post_info_fetches_info_endpoint_and_maps_403()
-> Result<(), Box<dyn std::error::Error>> {
    let post_id = Uuid::from_u128(320);
    let ch_id = Uuid::from_u128(10);
    let user_id = Uuid::from_u128(20);
    let ok_body = format!(
        r#"{{"id":"{post_id}","channel_id":"{ch_id}","user_id":"{user_id}","message":"info body","create_at":1700000001000,"edit_at":1700000002000}}"#
    );
    let err_resp = http_json_response(
        "403 Forbidden",
        r#"{"id":"api.context.permissions.app_error","message":"forbidden"}"#,
    );
    let mock = spawn_mock_api(vec![http_json_response("200 OK", &ok_body), err_resp])?;

    let info = load_post_info(&mock.api, &mock.sub, post_id).await?;
    let raw_request = mock.recorded.recv()?;
    assert!(
        raw_request.starts_with(&format!("GET /api/v4/posts/{post_id}/info HTTP/1.1")),
        "unexpected request line: {raw_request}"
    );
    assert_eq!(info.id, post_id);
    assert_eq!(info.message, "info body");

    let err = load_post_info(&mock.api, &mock.sub, post_id).await.err();
    assert!(matches!(
        err.map(|e| e.reason),
        Some(LoadErrorReason::Forbidden(_))
    ));
    assert_eq!(mock.requests.load(Ordering::SeqCst), 2);
    Ok(())
}
