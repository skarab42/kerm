//! Deterministic wire-format fixture tests for `kerm-chat-api` domain models and PHP quirks.

use kerm_chat_api::models::{
    broadcast::BroadcastAuth,
    channel::{
        Channel, ChannelMember, ChannelType, TeamUnread, ViewChannelResponse,
        compute_channel_unread,
    },
    post::PostList,
    server::{Server, ServerUserId},
    thread::UserThreadsResponse,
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
    assert_eq!(
        member.parsed_notify_props(),
        kerm_chat_api::ChannelNotifyProps::default()
    );

    let summary = compute_channel_unread(&channel, &member);
    assert_eq!(summary.unread_count, 5);
    assert_eq!(summary.unread_root_count, 2);
    assert_eq!(summary.mention_root_count, 1);
    assert!(summary.has_unread);
    Ok(())
}

#[test]
fn parses_and_applies_channel_notify_props_preserving_unknown_keys() -> Result<(), serde_json::Error>
{
    use kerm_chat_api::{
        ChannelAutoFollowThreads, ChannelIgnoreMentions, ChannelMarkUnread, ChannelNotifyLevel,
        ChannelNotifyProps, ChannelThreadNotify,
    };

    let mut member: ChannelMember = serde_json::from_str(
        r#"{"channel_id":"550e8400-e29b-41d4-a716-446655440020","user_id":"550e8400-e29b-41d4-a716-446655440010","notify_props":{"mark_unread":"mention","desktop":"none","desktop_threads":"none","push":"all","push_threads":"none","ignore_channel_mentions":"on","channel_auto_follow_threads":"on","email":"default"}}"#,
    )?;
    assert!(member.is_muted());
    assert_eq!(
        member.parsed_notify_props(),
        ChannelNotifyProps {
            mark_unread: ChannelMarkUnread::Mention,
            desktop: ChannelNotifyLevel::None,
            desktop_threads: ChannelThreadNotify::None,
            push: ChannelNotifyLevel::All,
            push_threads: ChannelThreadNotify::None,
            ignore_channel_mentions: ChannelIgnoreMentions::On,
            channel_auto_follow_threads: ChannelAutoFollowThreads::On,
        }
    );

    let updated = ChannelNotifyProps {
        mark_unread: ChannelMarkUnread::All,
        desktop: ChannelNotifyLevel::Mention,
        desktop_threads: ChannelThreadNotify::All,
        push: ChannelNotifyLevel::Default,
        push_threads: ChannelThreadNotify::All,
        ignore_channel_mentions: ChannelIgnoreMentions::Off,
        channel_auto_follow_threads: ChannelAutoFollowThreads::Off,
    };
    updated.apply_to_map(&mut member.notify_props);
    assert_eq!(member.parsed_notify_props(), updated);
    assert_eq!(
        member
            .notify_props
            .get("email")
            .and_then(serde_json::Value::as_str),
        Some("default")
    );
    Ok(())
}

#[test]
fn thread_replies_only_do_not_mark_channel_unread() -> Result<(), serde_json::Error> {
    let channel: Channel = serde_json::from_str(
        r#"{
            "id": "550e8400-e29b-41d4-a716-446655440021",
            "team_id": "550e8400-e29b-41d4-a716-446655440000",
            "type": "O",
            "display_name": "Threads",
            "name": "threads",
            "total_msg_count": 15,
            "total_msg_count_root": 10
        }"#,
    )?;
    let member: ChannelMember = serde_json::from_str(
        r#"{
            "channel_id": "550e8400-e29b-41d4-a716-446655440021",
            "user_id": "550e8400-e29b-41d4-a716-446655440010",
            "msg_count": 10,
            "msg_count_root": 10,
            "mention_count": 2,
            "mention_count_root": 0,
            "urgent_mention_count": 0
        }"#,
    )?;

    let summary = compute_channel_unread(&channel, &member);
    assert_eq!(summary.unread_count, 5);
    assert_eq!(summary.unread_root_count, 0);
    assert_eq!(summary.mention_count, 2);
    assert_eq!(summary.mention_root_count, 0);
    assert!(!summary.has_unread);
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

#[test]
fn deserializes_user_threads_with_null_fields() -> Result<(), serde_json::Error> {
    let empty_json = r#"{
        "total": null,
        "total_unread_threads": null,
        "total_unread_mentions": null,
        "threads": null
    }"#;
    let empty: UserThreadsResponse = serde_json::from_str(empty_json)?;
    assert_eq!(empty, UserThreadsResponse::default());

    let populated_json = r#"{
        "total": 1,
        "total_unread_threads": null,
        "total_unread_mentions": null,
        "threads": [{
            "id": "550e8400-e29b-41d4-a716-446655440030",
            "reply_count": null,
            "last_reply_at": null,
            "last_viewed_at": null,
            "unread_replies": null,
            "unread_mentions": null,
            "post": {
                "id": "550e8400-e29b-41d4-a716-446655440030",
                "channel_id": "550e8400-e29b-41d4-a716-446655440020",
                "user_id": "550e8400-e29b-41d4-a716-446655440010",
                "message": null,
                "create_at": null
            }
        }]
    }"#;
    let populated: UserThreadsResponse = serde_json::from_str(populated_json)?;
    assert_eq!(populated.total, 1);
    assert_eq!(populated.total_unread_threads, 0);
    assert_eq!(populated.total_unread_mentions, 0);
    assert_eq!(populated.threads.len(), 1);
    let thread = &populated.threads[0];
    assert_eq!(thread.reply_count, 0);
    assert_eq!(thread.last_reply_at, 0);
    assert_eq!(thread.last_viewed_at, 0);
    assert_eq!(thread.unread_replies, 0);
    assert_eq!(thread.unread_mentions, 0);
    assert_eq!(thread.post.message, "");
    assert_eq!(thread.post.create_at, 0);
    Ok(())
}

#[test]
fn deserializes_team_unread_with_null_urgent_mention_count() -> Result<(), serde_json::Error> {
    let json = r#"{
        "team_id": "550e8400-e29b-41d4-a716-446655440000",
        "msg_count": 3,
        "mention_count": 1,
        "msg_count_root": null,
        "mention_count_root": null,
        "urgent_mention_count": null
    }"#;
    let unread: TeamUnread = serde_json::from_str(json)?;
    assert_eq!(unread.msg_count, 3);
    assert_eq!(unread.mention_count, 1);
    assert_eq!(unread.msg_count_root, None);
    assert_eq!(unread.mention_count_root, None);
    assert_eq!(unread.urgent_mention_count, 0);
    Ok(())
}
