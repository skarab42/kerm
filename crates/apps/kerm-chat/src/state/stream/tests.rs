use kerm_chat_api::models::post::Post;
use serde_json::json;
use uuid::Uuid;

use super::MessageStreamState;

#[test]
fn latest_own_post_skips_webhook_posts_carrying_creator_user_id() -> Result<(), serde_json::Error> {
    let me_id = Uuid::from_u128(99);
    let ch_id = Uuid::from_u128(1);
    let human: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(10),
        "channel_id": ch_id,
        "user_id": me_id,
        "message": "my own message",
        "create_at": 1_765_026_000_000_u64,
    }))?;
    let webhook: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(11),
        "channel_id": ch_id,
        "user_id": me_id,
        "message": "automated alert",
        "create_at": 1_765_026_010_000_u64,
        "props": {
            "from_webhook": "true",
            "override_username": "Grafana Alerting",
        }
    }))?;
    let bot_post: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(12),
        "channel_id": ch_id,
        "user_id": me_id,
        "message": "bot notice",
        "create_at": 1_765_026_020_000_u64,
        "props": {
            "from_bot": "true",
            "override_username": "Release Bot",
        }
    }))?;

    let mut stream = MessageStreamState::with_posts(vec![human.clone(), webhook.clone(), bot_post]);
    assert_eq!(stream.latest_own_post(me_id).map(|p| p.id), Some(human.id));

    stream.selected_post_id = Some(webhook.id);
    assert_eq!(
        stream.selected_own_post(me_id).map(|p| p.id),
        Some(webhook.id)
    );
    Ok(())
}

#[test]
fn capture_bottom_anchor_skips_trailing_system_post() -> Result<(), serde_json::Error> {
    let ch_id = Uuid::from_u128(1);
    let user_post: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(20),
        "channel_id": ch_id,
        "user_id": Uuid::from_u128(99),
        "message": "regular message",
        "create_at": 1_765_026_000_000_u64,
    }))?;
    let system_post: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(21),
        "channel_id": ch_id,
        "user_id": Uuid::from_u128(99),
        "type": "system_join_channel",
        "message": "alice joined the channel",
        "create_at": 1_765_026_010_000_u64,
    }))?;
    let stream = MessageStreamState::with_posts(vec![user_post.clone(), system_post]);
    stream.capture_bottom_anchor();
    assert_eq!(stream.pending_anchor.get(), Some((user_post.id, 1)));
    Ok(())
}

#[test]
fn horizontal_post_scroll_clamps_and_bumps_revision_only_on_change() {
    let post_id = Uuid::from_u128(77);
    let mut stream = MessageStreamState::default();
    stream
        .render_cache
        .borrow_mut()
        .post_max_scroll_x
        .insert(post_id, 12);

    let rev0 = stream.posts_revision;
    assert!(stream.post_has_horizontal_overflow(post_id));
    assert!(!stream.scroll_post_horizontal(post_id, -6));
    assert_eq!(stream.posts_revision, rev0);

    assert!(stream.scroll_post_horizontal(post_id, 6));
    assert_eq!(stream.post_scroll_x(post_id), 6);
    assert_eq!(stream.posts_revision, rev0 + 1);

    assert!(stream.scroll_post_horizontal(post_id, 20));
    assert_eq!(stream.post_scroll_x(post_id), 12);
    assert_eq!(stream.posts_revision, rev0 + 2);

    assert!(!stream.scroll_post_horizontal(post_id, 6));
    assert_eq!(stream.posts_revision, rev0 + 2);

    assert!(stream.set_post_scroll_x(post_id, 0));
    assert_eq!(stream.post_scroll_x(post_id), 0);
    assert!(stream.post_scroll_x.is_empty());
    assert_eq!(stream.posts_revision, rev0 + 3);
}

#[test]
fn expanded_transcripts_toggles_bumps_revision_and_cleans_up_on_remove_and_reset()
-> Result<(), serde_json::Error> {
    let post: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(88),
        "channel_id": Uuid::from_u128(1),
        "user_id": Uuid::from_u128(2),
        "message": "",
        "create_at": 1_765_026_000_000_u64,
    }))?;
    let post_id = post.id;
    let mut stream = MessageStreamState::with_posts(vec![post]);
    let rev0 = stream.posts_revision;

    assert!(!stream.is_transcript_expanded(post_id));
    assert!(stream.toggle_transcript_expanded(post_id));
    assert!(stream.is_transcript_expanded(post_id));
    assert_eq!(stream.posts_revision, rev0 + 1);

    assert!(!stream.toggle_transcript_expanded(post_id));
    assert!(!stream.is_transcript_expanded(post_id));
    assert_eq!(stream.posts_revision, rev0 + 2);

    assert!(stream.toggle_transcript_expanded(post_id));
    assert!(stream.remove_post(post_id));
    assert!(!stream.is_transcript_expanded(post_id));

    let other_id = Uuid::from_u128(89);
    assert!(stream.toggle_transcript_expanded(other_id));
    stream.reset();
    assert!(!stream.is_transcript_expanded(other_id));
    assert!(stream.expanded_transcripts.is_empty());
    Ok(())
}
