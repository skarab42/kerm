//! Runtime + reducer regression tests for overlapping pin/unpin toggle ordering and rollback fencing.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyModifiers};
use serde_json::json;
use tokio::time::timeout;

use super::{
    bookmark_tests::{Harness, POST_ID},
    draft_tests::{assert_no_next_request, request as next_request},
    effects::dispatch_effects,
};
use crate::{
    action::{Action, PostAction, reduce},
    state::BannerKind,
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const WAIT: Duration = Duration::from_secs(3);

fn press_pin(h: &mut Harness) {
    h.press_messages_key(KeyCode::Char('P'), KeyModifiers::SHIFT);
}

async fn drain_pin_succeeded(h: &mut Harness, expected_reqs: &[u64]) -> TestResult {
    for &expected_req in expected_reqs {
        let ok_action = timeout(WAIT, h.rx.recv())
            .await?
            .ok_or("missing SetPinnedSucceeded action")?;
        assert!(matches!(
            &ok_action,
            Action::Post(PostAction::SetPinnedSucceeded { request_id, post_id, .. })
                if *request_id == expected_req && *post_id == POST_ID
        ));
        let effects = reduce(&mut h.state, ok_action);
        dispatch_effects(None, &mut h.ctx, &h.state, effects);
    }
    Ok(())
}

#[tokio::test]
async fn overlapping_pin_toggles_serialize_and_ignore_stale_failure() -> TestResult {
    let mut h = Harness::new().await?;
    let pin_path = format!("POST /api/v4/posts/{POST_ID}/pin ");
    let unpin_path = format!("POST /api/v4/posts/{POST_ID}/unpin ");

    press_pin(&mut h);
    assert!(h.state.stream.buffer.posts[0].is_pinned);
    let first = next_request(&h.listener).await?;
    assert!(first.line.starts_with(&pin_path), "got: {}", first.line);

    press_pin(&mut h);
    assert!(!h.state.stream.buffer.posts[0].is_pinned);
    press_pin(&mut h);
    assert!(h.state.stream.buffer.posts[0].is_pinned);
    assert_no_next_request(
        &h.listener,
        "subsequent pin toggle reached HTTP before the first completed",
    )
    .await;

    first
        .respond(
            "500 Internal Server Error",
            json!({"id": "err", "message": "stale pin failed", "status_code": 500}),
        )
        .await?;
    let second = next_request(&h.listener).await?;
    assert!(second.line.starts_with(&unpin_path), "got: {}", second.line);
    second.respond("200 OK", json!({"status": "OK"})).await?;
    let third = next_request(&h.listener).await?;
    assert!(third.line.starts_with(&pin_path), "got: {}", third.line);
    third.respond("200 OK", json!({"status": "OK"})).await?;

    let stale_failure = timeout(WAIT, h.rx.recv())
        .await?
        .ok_or("missing stale SetPinnedFailed action")?;
    assert!(matches!(
        &stale_failure,
        Action::Post(PostAction::SetPinnedFailed(_, 1, post_id, _)) if *post_id == POST_ID
    ));
    let effects = reduce(&mut h.state, stale_failure);
    dispatch_effects(None, &mut h.ctx, &h.state, effects);
    drain_pin_succeeded(&mut h, &[2, 3]).await?;
    h.assert_no_pending_action().await;
    assert!(h.state.pin_requests.is_empty());

    assert!(h.state.stream.buffer.posts[0].is_pinned);
    assert_ne!(
        h.state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
    Ok(())
}

#[tokio::test]
async fn latest_pin_failure_rolls_back_and_surfaces_error() -> TestResult {
    let mut h = Harness::new().await?;
    let pin_path = format!("POST /api/v4/posts/{POST_ID}/pin ");

    press_pin(&mut h);
    assert!(h.state.stream.buffer.posts[0].is_pinned);
    let req = next_request(&h.listener).await?;
    assert!(req.line.starts_with(&pin_path), "got: {}", req.line);
    req.respond(
        "500 Internal Server Error",
        json!({"id": "err", "message": "pin failed", "status_code": 500}),
    )
    .await?;

    let action = timeout(WAIT, h.rx.recv())
        .await?
        .ok_or("missing SetPinnedFailed action")?;
    let effects = reduce(&mut h.state, action);
    dispatch_effects(None, &mut h.ctx, &h.state, effects);

    assert!(!h.state.stream.buffer.posts[0].is_pinned);
    assert_eq!(
        h.state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
    Ok(())
}

fn pinned_list_payload(channel_id: uuid::Uuid, user_id: &str) -> serde_json::Value {
    let post_id_str = POST_ID.to_string();
    json!({
        "order": [&post_id_str],
        "posts": {
            &post_id_str: {
                "id": &post_id_str,
                "channel_id": channel_id.to_string(),
                "user_id": user_id,
                "message": "Pinned post",
                "create_at": 1_700_000_000_000_u64,
                "is_pinned": true
            }
        }
    })
}

#[tokio::test]
async fn load_pinned_posts_waits_for_in_flight_pin_write_barrier() -> TestResult {
    let mut h = Harness::new().await?;
    let ch_id = h.state.active_channel_id.ok_or("missing active channel")?;
    let pin_path = format!("POST /api/v4/posts/{POST_ID}/pin ");
    let pinned_path = format!("GET /api/v4/channels/{ch_id}/pinned ");

    press_pin(&mut h);
    let pin_req = next_request(&h.listener).await?;
    assert!(pin_req.line.starts_with(&pin_path), "got: {}", pin_req.line);

    h.press_messages_key(KeyCode::Char('p'), KeyModifiers::ALT);
    assert_no_next_request(
        &h.listener,
        "GET /pinned reached HTTP before in-flight pin write completed",
    )
    .await;

    pin_req.respond("200 OK", json!({"status": "OK"})).await?;
    let list_req = next_request(&h.listener).await?;
    assert!(
        list_req.line.starts_with(&pinned_path),
        "got: {}",
        list_req.line
    );
    let me_id = h.state.me.as_ref().map_or_default(|m| m.id.to_string());
    list_req
        .respond("200 OK", pinned_list_payload(ch_id, &me_id))
        .await?;

    for _ in 0..2 {
        let action = timeout(WAIT, h.rx.recv())
            .await?
            .ok_or("missing pin completion or PinnedLoaded action")?;
        let effects = reduce(&mut h.state, action);
        dispatch_effects(None, &mut h.ctx, &h.state, effects);
    }
    assert!(h.state.pin_requests.is_empty());
    assert!(matches!(
        &h.state.overlay,
        crate::state::Overlay::PinnedPosts(m) if !m.loading && m.posts.len() == 1 && m.posts[0].id == POST_ID
    ));
    Ok(())
}
