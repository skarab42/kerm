//! Deterministic protocol, event-classification, and backoff tests for `kerm-chat-rt`.

use std::time::Duration;

use kerm_chat_api::{Subdomain, models::broadcast::BroadcastAuth};
use kerm_chat_rt::{
    EVENT_CHANNEL_GROUP_ADDED, EVENT_CHANNEL_GROUP_REMOVED, EVENT_CHANNEL_RESTORED,
    EVENT_EPHEMERAL_MESSAGE, EVENT_PERSISTENT_NOTIFICATION_TRIGGERED,
    EVENT_POST_ACKNOWLEDGEMENT_ADDED, EVENT_POST_ACKNOWLEDGEMENT_REMOVED,
    backoff::ReconnectBackoff,
    event::{EventScope, classify_event_scope, normalize_event_name},
    protocol::{
        ConnectionEstablished, IncomingFrame, TypingPayload, WorkspaceSubscription,
        build_pusher_url, encode_client_typing, encode_ping, encode_pong, encode_subscribe,
        encode_unsubscribe,
    },
};
use uuid::Uuid;

#[test]
fn builds_canonical_pusher_url_and_channel_names() -> Result<(), Box<dyn std::error::Error>> {
    let url = build_pusher_url(None)?;
    assert_eq!(url.scheme(), "wss");
    assert_eq!(url.host_str(), Some("websocket.kchat.infomaniak.com"));
    assert_eq!(url.path(), "/app/kchat-key");
    assert!(url.query().is_some_and(|q| q.contains("protocol=7")));

    let team_id = Uuid::parse_str("550e8400-e29b-41d4-a716-446655440000")?;
    let team_user_id = Uuid::parse_str("550e8400-e29b-41d4-a716-446655440010")?;
    let sub = WorkspaceSubscription {
        subdomain: Subdomain::parse("acme")?,
        team_id,
        team_user_id,
        ik_user_id: 987_654,
    };

    assert_eq!(
        sub.channel_names(),
        [
            "private-team.550e8400-e29b-41d4-a716-446655440000".to_owned(),
            "presence-teamUser.550e8400-e29b-41d4-a716-446655440010".to_owned(),
            "presence-user.987654".to_owned(),
        ]
    );
    Ok(())
}

#[test]
fn decodes_double_encoded_connection_established_and_encodes_subscribe()
-> Result<(), Box<dyn std::error::Error>> {
    let raw = r#"{
        "event": "pusher:connection_established",
        "data": "{\"socket_id\":\"1234.5678\",\"activity_timeout\":120}"
    }"#;
    let frame: IncomingFrame = serde_json::from_str(raw)?;
    let established: ConnectionEstablished = frame.decode_data()?;
    assert_eq!(established.socket_id, "1234.5678");
    assert_eq!(established.activity_timeout, Some(120));

    let auth = BroadcastAuth {
        auth: "kchat-key:sig".to_owned(),
        channel_data: Some(r#"{"user_id":1}"#.to_owned()),
        shared_secret: None,
    };
    let encoded = encode_subscribe("presence-user.1", &auth)?;
    assert!(encoded.contains("pusher:subscribe"));
    assert!(encoded.contains("presence-user.1"));
    assert!(encoded.contains("channel_data"));

    let unsub = encode_unsubscribe("presence-channel.abc")?;
    assert!(unsub.contains("pusher:unsubscribe"));
    assert!(unsub.contains("presence-channel.abc"));

    assert!(encode_ping().contains("pusher:ping"));
    assert!(encode_pong().contains("pusher:pong"));
    Ok(())
}

#[test]
fn classifies_kchat_pusher_events_and_ignores_control_frames() {
    for (raw, expected) in [
        ("posted", Some(EventScope::Posts)),
        (EVENT_EPHEMERAL_MESSAGE, Some(EventScope::Posts)),
        (".Ephemeral_Message", Some(EventScope::Posts)),
        (".Post_Edited", Some(EventScope::Posts)),
        (EVENT_POST_ACKNOWLEDGEMENT_ADDED, Some(EventScope::Posts)),
        (".Post_Acknowledgement_Added", Some(EventScope::Posts)),
        (EVENT_POST_ACKNOWLEDGEMENT_REMOVED, Some(EventScope::Posts)),
        (".post_acknowledgement_removed", Some(EventScope::Posts)),
        (
            EVENT_PERSISTENT_NOTIFICATION_TRIGGERED,
            Some(EventScope::Posts),
        ),
        (
            ".Persistent_Notification_Triggered",
            Some(EventScope::Posts),
        ),
        ("scheduled_post_created", Some(EventScope::Posts)),
        (".Scheduled_Post_Updated", Some(EventScope::Posts)),
        ("scheduled_post_deleted", Some(EventScope::Posts)),
        ("channel_viewed", Some(EventScope::Channels)),
        (EVENT_CHANNEL_RESTORED, Some(EventScope::Channels)),
        (".channel_restored", Some(EventScope::Channels)),
        (EVENT_CHANNEL_GROUP_ADDED, Some(EventScope::Channels)),
        (".Channel_Group_Added", Some(EventScope::Channels)),
        (EVENT_CHANNEL_GROUP_REMOVED, Some(EventScope::Channels)),
        (".channel_group_removed", Some(EventScope::Channels)),
        ("emoji_added", Some(EventScope::Channels)),
        ("preference_changed", Some(EventScope::Channels)),
        ("preferences_changed", Some(EventScope::Channels)),
        ("preferences_deleted", Some(EventScope::Channels)),
        (".status_change", Some(EventScope::Status)),
        ("user_updated", Some(EventScope::Status)),
        (".Custom_Status_Changed", Some(EventScope::Status)),
        ("pusher:ping", None),
        ("pusher_internal:subscription_succeeded", None),
        ("unknown_event", None),
    ] {
        assert_eq!(classify_event_scope(raw), expected, "for event {raw}");
    }
    assert_eq!(normalize_event_name(" .Posted "), "posted");
}

#[test]
fn backoff_doubles_to_cap_with_equal_jitter_and_resets() {
    let mut backoff = ReconnectBackoff::with_seed(1, 10, 42);
    for (expected_attempt, cap_secs) in [(1, 1_u64), (2, 2), (3, 4), (4, 8), (5, 10)] {
        let (attempt, delay) = backoff.next_delay();
        assert_eq!(attempt, expected_attempt);
        assert!(delay >= Duration::from_millis(cap_secs * 500));
        assert!(delay <= Duration::from_secs(cap_secs));
    }

    backoff.reset();
    let (attempt, delay) = backoff.next_delay();
    assert_eq!(attempt, 1);
    assert!(delay >= Duration::from_millis(500));
    assert!(delay <= Duration::from_secs(1));
}

#[test]
fn roundtrips_wrapped_kchat_client_user_typing_frame() -> Result<(), Box<dyn std::error::Error>> {
    let channel_id = Uuid::parse_str("550e8400-e29b-41d4-a716-446655440020")?;
    let root_id = Uuid::parse_str("550e8400-e29b-41d4-a716-446655440030")?;
    let user_id = Uuid::parse_str("550e8400-e29b-41d4-a716-446655440010")?;

    let outgoing = encode_client_typing(channel_id, None, user_id, 1)?;
    assert!(outgoing.contains("client-user_typing"));
    assert!(outgoing.contains("\"action\":\"client-user_typing\""));
    assert!(outgoing.contains("\"seq\":1"));
    assert!(outgoing.contains("\"parent_id\":\"\""));
    assert!(outgoing.contains("presence-channel.550e8400-e29b-41d4-a716-446655440020"));

    let incoming: IncomingFrame = serde_json::from_str(&outgoing)?;
    let decoded = TypingPayload::from_frame(&incoming)?;
    assert_eq!(decoded.channel_id, channel_id);
    assert_eq!(decoded.parent_id, None);
    assert_eq!(decoded.user_id, user_id);

    let thread_outgoing = encode_client_typing(channel_id, Some(root_id), user_id, 7)?;
    assert!(thread_outgoing.contains("\"seq\":7"));
    assert!(thread_outgoing.contains(&format!("\"parent_id\":\"{root_id}\"")));
    let thread_incoming: IncomingFrame = serde_json::from_str(&thread_outgoing)?;
    let thread_decoded = TypingPayload::from_frame(&thread_incoming)?;
    assert_eq!(thread_decoded.channel_id, channel_id);
    assert_eq!(thread_decoded.parent_id, Some(root_id));
    assert_eq!(thread_decoded.user_id, user_id);
    Ok(())
}

#[test]
fn decodes_double_encoded_and_flat_typing_payloads() -> Result<(), Box<dyn std::error::Error>> {
    let channel_id = Uuid::parse_str("550e8400-e29b-41d4-a716-446655440020")?;
    let root_id = Uuid::parse_str("550e8400-e29b-41d4-a716-446655440030")?;
    let user_id = Uuid::parse_str("550e8400-e29b-41d4-a716-446655440010")?;

    let double_encoded = format!(
        r#"{{"event":"client-user_typing","channel":"presence-channel.{channel_id}","data":"{{\"action\":\"client-user_typing\",\"seq\":1,\"data\":{{\"channel_id\":\"{channel_id}\",\"parent_id\":\"{root_id}\",\"user_id\":\"{user_id}\"}}}}"}}"#
    );
    let frame: IncomingFrame = serde_json::from_str(&double_encoded)?;
    let decoded = TypingPayload::from_frame(&frame)?;
    assert_eq!(decoded.channel_id, channel_id);
    assert_eq!(decoded.parent_id, Some(root_id));
    assert_eq!(decoded.user_id, user_id);

    for raw_parent in ["", r#","parent_id":null"#, r#","parent_id":"""#] {
        let flat = format!(
            r#"{{"event":"client-user_typing","data":{{"channel_id":"{channel_id}","user_id":"{user_id}"{raw_parent}}}}}"#
        );
        let flat_frame: IncomingFrame = serde_json::from_str(&flat)?;
        let flat_decoded = TypingPayload::from_frame(&flat_frame)?;
        assert_eq!(flat_decoded.channel_id, channel_id);
        assert_eq!(flat_decoded.parent_id, None);
        assert_eq!(flat_decoded.user_id, user_id);
    }
    Ok(())
}
