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
        Action::Post(PostAction::SetPinnedFailed {
            post_id,
            previous_pinned: false,
            ..
        }) if *post_id == POST_ID
    ));
    let effects = reduce(&mut h.state, stale_failure);
    dispatch_effects(None, &mut h.ctx, &h.state, effects);
    h.assert_no_pending_action().await;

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
