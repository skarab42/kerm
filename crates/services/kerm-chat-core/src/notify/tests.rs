//! Unit tests for notification policy, command parsing, and payload formatting.

use std::{
    collections::{BTreeMap, HashMap},
    time::{Duration, Instant},
};

use kerm_chat_api::{
    ChannelAutoFollowThreads, ChannelIgnoreMentions, ChannelMarkUnread, ChannelNotifyLevel,
    ChannelNotifyProps, ChannelThreadNotify,
    models::{
        channel::{
            Channel, ChannelMember, ChannelType, ChannelUnreadSummary,
            UpdateChannelNotifyPropsRequest,
        },
        post::Post,
        user::{PresenceState, User},
    },
};
use uuid::Uuid;

use super::{
    CHANNEL_NOTIFY_COOLDOWN, IncomingPostNotifyContext, NotifyChannelArg, NotifyCommandArg,
    ThreadFollowState, format_notification_body, format_notification_title, format_window_title,
    is_locally_authored_root, parse_notify_channel_arg, parse_notify_command_arg,
    post_mentions_user, resolve_thread_follow_state, should_notify_incoming_post,
    should_notify_persistent_notification, total_unread_badge_count, upsert_member_notify_props,
};
use crate::{
    config::{NotificationConfig, NotifyMode},
    domain::{ChannelEntry, ThreadsFilter},
    threads_view::ThreadsInbox,
};

fn sample_post(channel_id: Uuid, user_id: Uuid, message: &str) -> Post {
    sample_post_with_id(Uuid::from_u128(1), channel_id, user_id, message)
}

fn sample_post_with_id(id: Uuid, channel_id: Uuid, user_id: Uuid, message: &str) -> Post {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "channel_id": channel_id,
        "user_id": user_id,
        "message": message,
        "create_at": 1_700_000_000_000_u64
    }))
    .unwrap_or_else(|err| unreachable!("valid post fixture: {err}"))
}

fn sample_user(id: Uuid, username: &str, nickname: &str) -> User {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "username": username,
        "nickname": nickname
    }))
    .unwrap_or_else(|err| unreachable!("valid user fixture: {err}"))
}

fn sample_channel_entry_with(id: Uuid, kind: &str, label: &str) -> ChannelEntry {
    let channel: Channel = serde_json::from_value(serde_json::json!({
        "id": id,
        "team_id": Uuid::from_u128(20),
        "type": kind,
        "display_name": label,
        "name": label.to_lowercase()
    }))
    .unwrap_or_else(|err| unreachable!("valid channel fixture: {err}"));
    ChannelEntry {
        channel,
        unread: ChannelUnreadSummary::default(),
        label: label.to_owned(),
        peer_status: None,
        muted: false,
    }
}

fn sample_channel_entry(muted: bool, unread_root_count: u64, mentions: u64) -> ChannelEntry {
    let mut entry = sample_channel_entry_with(Uuid::from_u128(10), "O", "general");
    entry.muted = muted;
    entry.unread = ChannelUnreadSummary {
        unread_root_count,
        mention_root_count: mentions,
        ..ChannelUnreadSummary::default()
    };
    entry
}

#[test]
fn post_mentions_user_respects_unicode_word_boundaries() {
    assert!(post_mentions_user("hey @alice check this", "alice"));
    assert!(post_mentions_user("PING @ALICE!", "alice"));
    assert!(post_mentions_user("thanks @alice.", "alice"));
    assert!(post_mentions_user("bonjour @éloïse!", "Éloïse"));
    assert!(post_mentions_user("@here please review", "alice"));
    assert!(post_mentions_user("cc @all", "alice"));
    assert!(post_mentions_user("@channel standup", "alice"));

    assert!(!post_mentions_user("hello @alicia", "alice"));
    assert!(!post_mentions_user("hello @alice_smith", "alice"));
    assert!(!post_mentions_user("hello @alice.smith", "alice"));
    assert!(!post_mentions_user("send to bob@all.com", "alice"));
    assert!(!post_mentions_user("just a plain message", "alice"));
}

#[test]
fn total_unread_badge_count_respects_muted_channels_and_threads() {
    let entries = vec![
        sample_channel_entry(false, 4, 1),
        sample_channel_entry(true, 9, 2),
    ];
    assert_eq!(total_unread_badge_count(&entries, 3, 5), 11);
}

fn base_notify_ctx(me_id: Uuid) -> IncomingPostNotifyContext<'static> {
    IncomingPostNotifyContext {
        config: NotificationConfig {
            mode: NotifyMode::Mentions,
            desktop: true,
            bell: false,
            title_badge: true,
            preview: true,
        },
        client_focused: false,
        viewed_channel_id: None,
        viewed_thread_id: None,
        me_id,
        me_username: "alice",
        me_status: Some(&PresenceState::Online),
        channel_kind: Some(ChannelType::Public),
        channel_muted: false,
        channel_notify: ChannelNotifyProps::default(),
        thread_follow: ThreadFollowState::Unknown,
    }
}

#[test]
fn should_notify_incoming_post_enforces_policy_and_cooldown() {
    let (me_id, bob_id, ch_id) = (
        Uuid::from_u128(100),
        Uuid::from_u128(200),
        Uuid::from_u128(300),
    );
    let mut last = HashMap::new();
    let t0 = Instant::now();
    let base = base_notify_ctx(me_id);

    let plain = sample_post(ch_id, bob_id, "hello world");
    let mention = sample_post(ch_id, bob_id, "hi @alice");
    assert!(!should_notify_incoming_post(&base, &plain, &mut last, t0));
    assert!(should_notify_incoming_post(&base, &mention, &mut last, t0));
    assert!(!should_notify_incoming_post(
        &base,
        &mention,
        &mut last,
        t0 + Duration::from_secs(1)
    ));
    assert!(should_notify_incoming_post(
        &base,
        &mention,
        &mut last,
        t0 + CHANNEL_NOTIFY_COOLDOWN
    ));

    let dnd = IncomingPostNotifyContext {
        me_status: Some(&PresenceState::Dnd),
        ..base
    };
    assert!(!should_notify_incoming_post(
        &dnd,
        &mention,
        &mut last,
        t0 + Duration::from_secs(10)
    ));
    let own = sample_post(ch_id, me_id, "@alice");
    assert!(!should_notify_incoming_post(
        &base,
        &own,
        &mut last,
        t0 + Duration::from_secs(10)
    ));
}

#[test]
fn should_notify_incoming_post_respects_per_channel_desktop_levels() {
    let (me_id, bob_id, ch_id) = (
        Uuid::from_u128(101),
        Uuid::from_u128(201),
        Uuid::from_u128(301),
    );
    let (t0, base) = (Instant::now(), base_notify_ctx(me_id));
    let plain = sample_post(ch_id, bob_id, "plain update");
    let mention = sample_post(ch_id, bob_id, "hi @alice");
    let check = |mode: NotifyMode, desktop: ChannelNotifyLevel, post: &Post| {
        let ctx = IncomingPostNotifyContext {
            config: NotificationConfig {
                mode,
                ..base.config
            },
            channel_notify: ChannelNotifyProps {
                desktop,
                ..ChannelNotifyProps::default()
            },
            ..base
        };
        should_notify_incoming_post(&ctx, post, &mut HashMap::new(), t0)
    };

    assert!(check(NotifyMode::Mentions, ChannelNotifyLevel::All, &plain));
    assert!(!check(NotifyMode::Off, ChannelNotifyLevel::All, &plain));
    assert!(!check(NotifyMode::All, ChannelNotifyLevel::None, &mention));
    assert!(!check(NotifyMode::All, ChannelNotifyLevel::Mention, &plain));
    assert!(check(
        NotifyMode::All,
        ChannelNotifyLevel::Mention,
        &mention
    ));
}

#[test]
fn should_notify_incoming_post_respects_ignore_mentions_and_desktop_threads() {
    let (me_id, bob_id, ch_id) = (
        Uuid::from_u128(102),
        Uuid::from_u128(202),
        Uuid::from_u128(302),
    );
    let (t0, base) = (Instant::now(), base_notify_ctx(me_id));
    let check = |channel_notify: ChannelNotifyProps, post: &Post| {
        let ctx = IncomingPostNotifyContext {
            channel_notify,
            ..base
        };
        should_notify_incoming_post(&ctx, post, &mut HashMap::new(), t0)
    };
    let direct = sample_post(ch_id, bob_id, "hi @alice");
    let ignore_props = ChannelNotifyProps {
        ignore_channel_mentions: ChannelIgnoreMentions::On,
        ..ChannelNotifyProps::default()
    };
    assert!(check(ignore_props, &direct));
    for msg in ["ping @channel", "ping @all", "ping @here"] {
        assert!(!check(ignore_props, &sample_post(ch_id, bob_id, msg)));
    }

    let mut reply = sample_post(ch_id, bob_id, "hi @alice");
    reply.root_id = Some(Uuid::from_u128(999));
    let no_threads = ChannelNotifyProps {
        desktop: ChannelNotifyLevel::All,
        desktop_threads: ChannelThreadNotify::None,
        ..ChannelNotifyProps::default()
    };
    assert!(!check(no_threads, &reply));
    assert!(check(no_threads, &direct));
}

#[test]
fn focused_client_suppresses_only_currently_viewed_channel_or_thread() {
    let (me_id, bob_id) = (Uuid::from_u128(103), Uuid::from_u128(203));
    let (active_ch, other_ch, open_root, other_root) = (
        Uuid::from_u128(303),
        Uuid::from_u128(304),
        Uuid::from_u128(403),
        Uuid::from_u128(404),
    );
    let t0 = Instant::now();
    let focused = IncomingPostNotifyContext {
        config: NotificationConfig {
            mode: NotifyMode::All,
            ..base_notify_ctx(me_id).config
        },
        client_focused: true,
        viewed_channel_id: Some(active_ch),
        viewed_thread_id: Some(open_root),
        ..base_notify_ctx(me_id)
    };

    let active_root = sample_post(active_ch, bob_id, "hi");
    let other_ch_post = sample_post(other_ch, bob_id, "ping");
    assert!(!should_notify_incoming_post(
        &focused,
        &active_root,
        &mut HashMap::new(),
        t0
    ));
    assert!(should_notify_incoming_post(
        &focused,
        &other_ch_post,
        &mut HashMap::new(),
        t0
    ));

    let mut open_thread_reply = sample_post(active_ch, bob_id, "in open thread");
    open_thread_reply.root_id = Some(open_root);
    let mut other_thread_reply = sample_post(active_ch, bob_id, "in other thread");
    other_thread_reply.root_id = Some(other_root);
    assert!(!should_notify_incoming_post(
        &focused,
        &open_thread_reply,
        &mut HashMap::new(),
        t0
    ));
    assert!(should_notify_incoming_post(
        &focused,
        &other_thread_reply,
        &mut HashMap::new(),
        t0
    ));
}

#[test]
fn system_ephemeral_and_ooo_presence_are_suppressed_while_integrations_notify() {
    let (me_id, bob_id, ch_id) = (
        Uuid::from_u128(104),
        Uuid::from_u128(204),
        Uuid::from_u128(305),
    );
    let t0 = Instant::now();
    let all = IncomingPostNotifyContext {
        config: NotificationConfig {
            mode: NotifyMode::All,
            ..base_notify_ctx(me_id).config
        },
        ..base_notify_ctx(me_id)
    };
    let fires = |ctx: &IncomingPostNotifyContext<'_>, post: &Post| {
        should_notify_incoming_post(ctx, post, &mut HashMap::new(), t0)
    };

    let mut system_post = sample_post(ch_id, bob_id, "bob joined");
    system_post.kind = Some("system_join_channel".to_owned());
    assert!(!fires(&all, &system_post));

    let mut ephemeral_post = sample_post(ch_id, bob_id, "only visible to you");
    ephemeral_post.kind = Some(kerm_chat_api::models::post::EPHEMERAL_POST_TYPE.to_owned());
    assert!(!fires(&all, &ephemeral_post));

    let mut bot_post = sample_post(ch_id, bob_id, "deploy succeeded");
    bot_post
        .props
        .insert("from_bot".to_owned(), serde_json::json!("true"));
    assert!(fires(&all, &bot_post));

    let mut webhook_post = sample_post(ch_id, bob_id, "alert triggered");
    webhook_post
        .props
        .insert("from_webhook".to_owned(), serde_json::json!("true"));
    assert!(fires(&all, &webhook_post));

    let ooo_status = PresenceState::Other("OOO".to_owned());
    let ooo_ctx = IncomingPostNotifyContext {
        me_status: Some(&ooo_status),
        ..all
    };
    assert!(!fires(&ooo_ctx, &sample_post(ch_id, bob_id, "hi @alice")));
}

#[test]
fn unfollowed_thread_suppresses_non_mentions_but_allows_direct_mentions() {
    let (me_id, bob_id, ch_id, root_id) = (
        Uuid::from_u128(105),
        Uuid::from_u128(205),
        Uuid::from_u128(306),
        Uuid::from_u128(406),
    );
    let t0 = Instant::now();
    let unfollowed = IncomingPostNotifyContext {
        config: NotificationConfig {
            mode: NotifyMode::All,
            ..base_notify_ctx(me_id).config
        },
        thread_follow: ThreadFollowState::Unfollowed,
        ..base_notify_ctx(me_id)
    };
    let reply = |msg: &str| {
        let mut post = sample_post(ch_id, bob_id, msg);
        post.root_id = Some(root_id);
        post
    };
    let fires = |ctx: &IncomingPostNotifyContext<'_>, post: &Post| {
        should_notify_incoming_post(ctx, post, &mut HashMap::new(), t0)
    };

    assert!(!fires(&unfollowed, &reply("plain reply")));
    assert!(fires(&unfollowed, &reply("hey @alice look")));

    let ignore_ch = IncomingPostNotifyContext {
        channel_notify: ChannelNotifyProps {
            ignore_channel_mentions: ChannelIgnoreMentions::On,
            ..ChannelNotifyProps::default()
        },
        ..unfollowed
    };
    assert!(!fires(&ignore_ch, &reply("ping @channel")));

    let desktop_none = IncomingPostNotifyContext {
        channel_notify: ChannelNotifyProps {
            desktop: ChannelNotifyLevel::None,
            ..ChannelNotifyProps::default()
        },
        ..unfollowed
    };
    assert!(!fires(&desktop_none, &reply("hey @alice look")));
}

#[test]
fn resolve_thread_follow_state_handles_precedence_refollow_and_stale_snapshot() {
    let (t1, t2) = (Uuid::from_u128(501), Uuid::from_u128(502));
    let mut inbox = ThreadsInbox::default();
    let req = inbox.begin_load(ThreadsFilter::All, true);
    assert!(inbox.apply_loaded(req, ThreadsFilter::All, false, Vec::new()));
    assert!(inbox.is_complete_all_snapshot());

    // Absent from complete All snapshot -> Unfollowed unless auto-follow or locally authored.
    assert_eq!(
        resolve_thread_follow_state(&inbox, Some(t1), ChannelAutoFollowThreads::Off, false),
        ThreadFollowState::Unfollowed
    );
    assert_eq!(
        resolve_thread_follow_state(&inbox, Some(t1), ChannelAutoFollowThreads::On, false),
        ThreadFollowState::Followed
    );
    assert_eq!(
        resolve_thread_follow_state(&inbox, Some(t1), ChannelAutoFollowThreads::Off, true),
        ThreadFollowState::Followed
    );

    // Explicit unfollow overrides locally authored & auto-follow; mark_followed re-follows.
    inbox.remove_unfollowed(t1);
    assert_eq!(
        resolve_thread_follow_state(&inbox, Some(t1), ChannelAutoFollowThreads::On, true),
        ThreadFollowState::Unfollowed
    );
    inbox.mark_followed(t1);
    assert_eq!(
        resolve_thread_follow_state(&inbox, Some(t1), ChannelAutoFollowThreads::Off, false),
        ThreadFollowState::Followed
    );

    // Stale snapshot invalidates complete-snapshot assumption for unknown threads.
    inbox.mark_snapshot_stale();
    assert!(!inbox.is_complete_all_snapshot());
    assert_eq!(
        resolve_thread_follow_state(&inbox, Some(t2), ChannelAutoFollowThreads::Off, false),
        ThreadFollowState::Unknown
    );
}

#[test]
fn is_locally_authored_root_checks_channel_posts_and_thread_root() {
    let (me_id, bob_id, ch_id) = (
        Uuid::from_u128(510),
        Uuid::from_u128(511),
        Uuid::from_u128(512),
    );
    let (r_mine, r_bob, r_thread, r_missing) = (
        Uuid::from_u128(520),
        Uuid::from_u128(521),
        Uuid::from_u128(522),
        Uuid::from_u128(523),
    );
    let channel_posts = vec![
        sample_post_with_id(r_mine, ch_id, me_id, "my root"),
        sample_post_with_id(r_bob, ch_id, bob_id, "bob root"),
    ];
    let my_thread_root = sample_post_with_id(r_thread, ch_id, me_id, "thread root");
    let bob_thread_root = sample_post_with_id(r_thread, ch_id, bob_id, "bob thread root");

    assert!(is_locally_authored_root(
        &channel_posts,
        None,
        r_mine,
        me_id
    ));
    assert!(!is_locally_authored_root(
        &channel_posts,
        None,
        r_bob,
        me_id
    ));
    assert!(is_locally_authored_root(
        &channel_posts,
        Some(&my_thread_root),
        r_thread,
        me_id
    ));
    assert!(!is_locally_authored_root(
        &channel_posts,
        Some(&bob_thread_root),
        r_thread,
        me_id
    ));
    assert!(!is_locally_authored_root(
        &channel_posts,
        Some(&my_thread_root),
        r_missing,
        me_id
    ));
}

#[test]
fn parse_notify_channel_arg_handles_case_whitespace_targets_and_non_matches() {
    assert_eq!(
        parse_notify_channel_arg("channel"),
        Some(NotifyChannelArg::Active)
    );
    assert_eq!(
        parse_notify_channel_arg("CHANNEL"),
        Some(NotifyChannelArg::Active)
    );
    assert_eq!(
        parse_notify_channel_arg("channel   "),
        Some(NotifyChannelArg::Active)
    );
    assert_eq!(
        parse_notify_channel_arg("channel #general"),
        Some(NotifyChannelArg::Target("#general"))
    );
    assert_eq!(
        parse_notify_channel_arg("Channel  alice"),
        Some(NotifyChannelArg::Target("alice"))
    );
    assert_eq!(parse_notify_channel_arg("mentions"), None);
    assert_eq!(parse_notify_channel_arg("channels"), None);
    assert_eq!(parse_notify_channel_arg(""), None);
}

#[test]
fn parse_notify_command_arg_parses_channel_test_modes_and_rejects_unknown() {
    assert_eq!(
        parse_notify_command_arg("  channel  "),
        Some(NotifyCommandArg::Channel(NotifyChannelArg::Active))
    );
    assert_eq!(
        parse_notify_command_arg("channel #ops"),
        Some(NotifyCommandArg::Channel(NotifyChannelArg::Target("#ops")))
    );
    assert_eq!(
        parse_notify_command_arg("test"),
        Some(NotifyCommandArg::Test)
    );
    assert_eq!(
        parse_notify_command_arg("  TEST "),
        Some(NotifyCommandArg::Test)
    );
    assert_eq!(
        parse_notify_command_arg("off"),
        Some(NotifyCommandArg::Mode(NotifyMode::Off))
    );
    assert_eq!(
        parse_notify_command_arg("MENTIONS"),
        Some(NotifyCommandArg::Mode(NotifyMode::Mentions))
    );
    assert_eq!(
        parse_notify_command_arg(" all "),
        Some(NotifyCommandArg::Mode(NotifyMode::All))
    );
    assert_eq!(parse_notify_command_arg(""), None);
    assert_eq!(parse_notify_command_arg("bogus"), None);
}

#[test]
fn format_window_title_prefixes_positive_unread_count_only() {
    assert_eq!(format_window_title("kerm-chat", 0), "kerm-chat");
    assert_eq!(format_window_title("kerm-chat", 1), "(1) kerm-chat");
    assert_eq!(format_window_title("kerm-chat", 42), "(42) kerm-chat");
}

#[test]
fn format_notification_title_handles_channel_kinds_hash_dedup_sanitization_and_fallback() {
    let (pub_id, pub_hash_id, priv_id, priv_hash_id, dm_id, grp_id, missing_id) = (
        Uuid::from_u128(901),
        Uuid::from_u128(902),
        Uuid::from_u128(903),
        Uuid::from_u128(904),
        Uuid::from_u128(905),
        Uuid::from_u128(906),
        Uuid::from_u128(907),
    );
    let entries = vec![
        sample_channel_entry_with(pub_id, "O", "general\x1b[31m\x07"),
        sample_channel_entry_with(pub_hash_id, "O", "#announcements"),
        sample_channel_entry_with(priv_id, "P", "secret"),
        sample_channel_entry_with(priv_hash_id, "P", "#ops"),
        sample_channel_entry_with(dm_id, "D", "Alice\x1b[2J"),
        sample_channel_entry_with(grp_id, "G", "Alice, Bob"),
    ];

    assert_eq!(
        format_notification_title(&entries, pub_id, "kerm-chat"),
        "#general"
    );
    assert_eq!(
        format_notification_title(&entries, pub_hash_id, "kerm-chat"),
        "#announcements"
    );
    assert_eq!(
        format_notification_title(&entries, priv_id, "kerm-chat"),
        "#secret"
    );
    assert_eq!(
        format_notification_title(&entries, priv_hash_id, "kerm-chat"),
        "#ops"
    );
    assert_eq!(
        format_notification_title(&entries, dm_id, "kerm-chat"),
        "Alice"
    );
    assert_eq!(
        format_notification_title(&entries, grp_id, "kerm-chat"),
        "Alice, Bob"
    );
    assert_eq!(
        format_notification_title(&entries, missing_id, "kerm-chat"),
        "kerm-chat"
    );
}

#[test]
fn format_notification_body_handles_preview_markdown_attachments_author_and_sanitization() {
    let (bob_id, control_id, unknown_id, ch_id) = (
        Uuid::from_u128(910),
        Uuid::from_u128(911),
        Uuid::from_u128(912),
        Uuid::from_u128(913),
    );
    let users = HashMap::from([
        (bob_id, sample_user(bob_id, "bob", "Bob\x1b[31m")),
        (control_id, sample_user(control_id, "\x1b[2J", "\x07")),
    ]);

    let md_post = sample_post(ch_id, bob_id, "Hello **world** `code`\x1b[32m!");
    assert_eq!(
        format_notification_body(&md_post, &users, false, "New message"),
        "New message"
    );
    assert_eq!(
        format_notification_body(&md_post, &users, true, "New message"),
        "Bob: Hello world code!"
    );

    let unknown_author_post = sample_post(ch_id, unknown_id, "Plain text");
    assert_eq!(
        format_notification_body(&unknown_author_post, &users, true, "New message"),
        "Plain text"
    );

    let sanitized_empty_author = sample_post(ch_id, control_id, "Clean body");
    assert_eq!(
        format_notification_body(&sanitized_empty_author, &users, true, "New message"),
        "Clean body"
    );

    let mut attachment_post = sample_post(ch_id, bob_id, "   ");
    attachment_post.props.insert(
        "attachments".to_owned(),
        serde_json::json!([{ "fallback": "*Alert* \x1b[31mdown" }]),
    );
    assert_eq!(
        format_notification_body(&attachment_post, &users, true, "New message"),
        "Bob: Alert down"
    );

    let empty_post = sample_post(ch_id, bob_id, "   \x1b[2J  ");
    assert_eq!(
        format_notification_body(&empty_post, &users, true, "New message"),
        "Bob: New message"
    );
}

#[test]
fn upsert_member_notify_props_updates_existing_preserving_counters() {
    let ch_existing = Uuid::from_u128(601);
    let user_id = Uuid::from_u128(700);
    let mut members = HashMap::from([(
        ch_existing,
        ChannelMember {
            channel_id: ch_existing,
            user_id,
            last_viewed_at: 1_234,
            msg_count: 42,
            mention_count: 3,
            msg_count_root: 20,
            mention_count_root: 1,
            urgent_mention_count: 0,
            notify_props: BTreeMap::new(),
            roles: String::new(),
            scheme_user: false,
            scheme_admin: false,
            scheme_guest: false,
        },
    )]);

    let req = UpdateChannelNotifyPropsRequest::from_props(
        ch_existing,
        user_id,
        ChannelNotifyProps {
            mark_unread: ChannelMarkUnread::Mention,
            desktop: ChannelNotifyLevel::None,
            ..ChannelNotifyProps::default()
        },
    );
    assert!(upsert_member_notify_props(&mut members, None, &req));
    let updated = &members[&ch_existing];
    assert_eq!(updated.msg_count, 42);
    assert_eq!(updated.last_viewed_at, 1_234);
    assert_eq!(updated.mention_count, 3);
    assert!(updated.is_muted());
    assert_eq!(
        updated.parsed_notify_props().desktop,
        ChannelNotifyLevel::None
    );
}

#[test]
fn upsert_member_notify_props_inserts_new_or_ignores_missing_user() {
    let (ch_new, ch_missing, user_id) = (
        Uuid::from_u128(602),
        Uuid::from_u128(603),
        Uuid::from_u128(700),
    );
    let mut members = HashMap::new();

    let insert_new = UpdateChannelNotifyPropsRequest::from_props(
        ch_new,
        user_id,
        ChannelNotifyProps {
            desktop: ChannelNotifyLevel::All,
            ..ChannelNotifyProps::default()
        },
    );
    assert!(upsert_member_notify_props(
        &mut members,
        Some(user_id),
        &insert_new
    ));
    let inserted = &members[&ch_new];
    assert_eq!(
        (inserted.channel_id, inserted.user_id, inserted.msg_count),
        (ch_new, user_id, 0)
    );
    assert_eq!(
        inserted.parsed_notify_props().desktop,
        ChannelNotifyLevel::All
    );

    let missing_req = UpdateChannelNotifyPropsRequest::from_props(
        ch_missing,
        user_id,
        ChannelNotifyProps::default(),
    );
    assert!(!upsert_member_notify_props(
        &mut members,
        None,
        &missing_req
    ));
    assert!(!members.contains_key(&ch_missing));
}

#[test]
fn persistent_notification_bypasses_mute_mentions_and_channel_props() {
    let (me_id, bob_id, ch_id) = (
        Uuid::from_u128(801),
        Uuid::from_u128(802),
        Uuid::from_u128(803),
    );
    let plain = sample_post(ch_id, bob_id, "urgent outage without mention");
    let muted_mentions = IncomingPostNotifyContext {
        channel_muted: true,
        channel_notify: ChannelNotifyProps {
            desktop: ChannelNotifyLevel::None,
            ..ChannelNotifyProps::default()
        },
        ..base_notify_ctx(me_id)
    };
    assert!(should_notify_persistent_notification(
        &muted_mentions,
        &plain
    ));
}

#[test]
fn persistent_notification_respects_global_guards() {
    let (me_id, bob_id, ch_id) = (
        Uuid::from_u128(801),
        Uuid::from_u128(802),
        Uuid::from_u128(803),
    );
    let base = base_notify_ctx(me_id);
    let plain = sample_post(ch_id, bob_id, "urgent outage");

    let mode_off = IncomingPostNotifyContext {
        config: NotificationConfig {
            mode: NotifyMode::Off,
            ..base.config
        },
        ..base
    };
    let no_sink = IncomingPostNotifyContext {
        config: NotificationConfig {
            desktop: false,
            bell: false,
            ..base.config
        },
        ..base
    };
    let viewed = IncomingPostNotifyContext {
        client_focused: true,
        viewed_channel_id: Some(ch_id),
        ..base
    };
    let dnd = IncomingPostNotifyContext {
        me_status: Some(&PresenceState::Dnd),
        ..base
    };
    for ctx in [mode_off, no_sink, viewed, dnd] {
        assert!(!should_notify_persistent_notification(&ctx, &plain));
    }

    assert!(!should_notify_persistent_notification(
        &base,
        &sample_post(ch_id, me_id, "own urgent")
    ));
    let mut sys = sample_post(ch_id, bob_id, "sys");
    sys.kind = Some("system_join_channel".to_owned());
    assert!(!should_notify_persistent_notification(&base, &sys));
    let mut eph = sample_post(ch_id, bob_id, "eph");
    eph.kind = Some(kerm_chat_api::models::post::EPHEMERAL_POST_TYPE.to_owned());
    assert!(!should_notify_persistent_notification(&base, &eph));
}

#[test]
fn notification_body_resolves_message_less_mail_attachment_summary() -> Result<(), serde_json::Error>
{
    let bob_id = Uuid::from_u128(810);
    let bob: User = serde_json::from_value(serde_json::json!({
        "id": bob_id,
        "user_id": 810,
        "username": "bob"
    }))?;
    let users = HashMap::from([(bob_id, bob)]);
    let mail_post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(811),
        "channel_id": Uuid::from_u128(812),
        "user_id": bob_id,
        "type": kerm_chat_api::models::post::MAIL_ATTACHMENT_POST_TYPE,
        "message": "",
        "create_at": 1_700_000_000_000_u64,
        "props": {
            "mail_attachment": {
                "from": "ops@example.com",
                "subject": "Incident #7"
            }
        }
    }))?;
    assert_eq!(
        format_notification_body(&mail_post, &users, true, "New message"),
        "bob: Incident #7 — ops@example.com"
    );
    Ok(())
}
