//! Deterministic wire-format fixture tests for `kerm-chat-api` domain models and PHP quirks.

use kerm_chat_api::models::{
    broadcast::BroadcastAuth,
    channel::{Channel, ChannelMember, ChannelType, ViewChannelResponse, compute_channel_unread},
    post::PostList,
    server::{Server, ServerUserId},
    user::{CurrentUser, PresenceState, UserStatus},
};

#[test]
fn deserializes_servers_with_polymorphic_status_badges_and_user_id() -> Result<(), serde_json::Error>
{
    let json = r#"[
        {
            "id": "550e8400-e29b-41d4-a716-446655440000",
            "name": "acme-team",
            "display_name": "Acme",
            "user_id": 4242,
            "status": { "status": "online", "manual": 1 },
            "badges": 3
        },
        {
            "id": "550e8400-e29b-41d4-a716-446655440001",
            "name": "beta",
            "display_name": "Beta",
            "user_id": "550e8400-e29b-41d4-a716-446655440099",
            "status": "away",
            "badges": { "mentions": 1, "unreads": 4, "total": 5 }
        }
    ]"#;

    let servers: Vec<Server> = serde_json::from_str(json)?;
    assert_eq!(servers.len(), 2);
    assert_eq!(servers[0].name.as_str(), "acme-team");
    assert_eq!(servers[0].user_id, Some(ServerUserId::Numeric(4242)));
    assert_eq!(servers[0].status.as_deref(), Some("online"));
    assert_eq!(servers[0].badges.and_then(|b| b.total), Some(3));
    assert_eq!(servers[1].status.as_deref(), Some("away"));
    assert_eq!(servers[1].badges.and_then(|b| b.mentions), Some(1));
    Ok(())
}

#[test]
fn deserializes_current_user_and_php_boolean_status() -> Result<(), serde_json::Error> {
    let me_json = r#"{
        "id": "550e8400-e29b-41d4-a716-446655440010",
        "user_id": 123456,
        "username": "alice",
        "nickname": "Alice"
    }"#;
    let me: CurrentUser = serde_json::from_str(me_json)?;
    assert_eq!(me.user_id, 123_456);
    assert_eq!(me.username, "alice");

    let statuses_json = r#"[
        { "user_id": "550e8400-e29b-41d4-a716-446655440010", "status": "dnd", "manual": 1 },
        { "user_id": "550e8400-e29b-41d4-a716-446655440011", "status": "online", "manual": 0 }
    ]"#;
    let statuses: Vec<UserStatus> = serde_json::from_str(statuses_json)?;
    assert_eq!(statuses[0].status, PresenceState::Dnd);
    assert!(statuses[0].manual);
    assert_eq!(statuses[1].status, PresenceState::Online);
    assert!(!statuses[1].manual);
    Ok(())
}

#[test]
fn computes_channel_unreads_and_handles_php_empty_notify_props() -> Result<(), serde_json::Error> {
    let channel_json = r#"{
        "id": "550e8400-e29b-41d4-a716-446655440020",
        "team_id": "550e8400-e29b-41d4-a716-446655440000",
        "type": "O",
        "display_name": "General",
        "name": "general",
        "total_msg_count": 42,
        "total_msg_count_root": 20
    }"#;
    let member_json = r#"{
        "channel_id": "550e8400-e29b-41d4-a716-446655440020",
        "user_id": "550e8400-e29b-41d4-a716-446655440010",
        "msg_count": 37,
        "msg_count_root": 18,
        "mention_count": 1,
        "mention_count_root": 1,
        "urgent_mention_count": 0,
        "notify_props": []
    }"#;

    let channel: Channel = serde_json::from_str(channel_json)?;
    let member: ChannelMember = serde_json::from_str(member_json)?;
    assert_eq!(channel.kind, ChannelType::Public);
    assert!(!member.is_muted());

    let summary = compute_channel_unread(&channel, &member);
    assert_eq!(summary.unread_count, 5);
    assert_eq!(summary.unread_root_count, 2);
    assert_eq!(summary.mention_root_count, 1);
    assert!(summary.has_unread);
    Ok(())
}

#[test]
fn deserializes_post_list_with_php_quirks_and_has_limitation() -> Result<(), serde_json::Error> {
    let empty_list_json = r#"{
        "order": [],
        "posts": [],
        "next_post_id": "",
        "prev_post_id": "",
        "has_limitation": "2025-12-01 00:00:00"
    }"#;
    let empty_list: PostList = serde_json::from_str(empty_list_json)?;
    assert!(empty_list.posts.is_empty());
    assert!(empty_list.next_post_id.is_none());
    assert!(empty_list.has_limitation);

    let posts_json = r#"{
        "order": ["550e8400-e29b-41d4-a716-446655440030"],
        "posts": {
            "550e8400-e29b-41d4-a716-446655440030": {
                "id": "550e8400-e29b-41d4-a716-446655440030",
                "channel_id": "550e8400-e29b-41d4-a716-446655440020",
                "user_id": "550e8400-e29b-41d4-a716-446655440010",
                "root_id": "",
                "message": "Hello **kerm** :rocket:",
                "type": "",
                "create_at": 1765026000000,
                "is_pinned": null,
                "reply_count": 2,
                "file_ids": null,
                "props": [],
                "metadata": {
                    "embeds": [{ "type": "opengraph", "url": "https://infomaniak.com", "data": [] }],
                    "files": null,
                    "reactions": null
                }
            }
        },
        "has_next": null,
        "has_limitation": false
    }"#;
    let list: PostList = serde_json::from_str(posts_json)?;
    assert!(!list.has_limitation);
    assert_eq!(list.order.len(), 1);
    let post = list.posts.get(&list.order[0]);
    assert!(post.is_some_and(|p| !p.is_system() && !p.is_thread_reply() && p.reply_count == 2));
    Ok(())
}

#[test]
fn deserializes_view_channel_and_redacts_broadcast_auth() -> Result<(), serde_json::Error> {
    let view: ViewChannelResponse =
        serde_json::from_str(r#"{"status": "OK", "last_viewed_at_times": []}"#)?;
    assert_eq!(view.status, "OK");
    assert!(view.last_viewed_at_times.is_empty());

    let auth: BroadcastAuth = serde_json::from_str(
        r#"{"auth": "kchat-key:secret-signature", "channel_data": "{\"user_id\":1}"}"#,
    )?;
    let debug = format!("{auth:?}");
    assert!(!debug.contains("secret-signature"));
    assert!(debug.contains("REDACTED"));
    Ok(())
}
