use std::collections::{BTreeMap, HashMap};

use kerm_chat_api::{
    Subdomain,
    models::{
        channel::{Channel, ChannelType, ChannelUnreadSummary},
        post::{Post, PostList},
        server::Server,
        user::{CustomStatus, PresenceState, User},
    },
};
use serde_json::json;
use uuid::Uuid;

use super::{
    CUSTOM_STATUS_MAX_CHARS, DmPickerItem, DmPickerLookupContext, SavedPostLookupContext,
    StatusCommandArg, SwitcherItem, ToggleGmPeerOutcome, apply_pinned_post_edit,
    build_gm_participant_ids, channel_display_target, dm_picker_candidates, dm_picker_items,
    existing_dm_for_user, existing_dm_in_channels, filtered_saved_posts, filtered_servers,
    filtered_switcher_entries, filtered_switcher_items, find_channel_by_query, find_channel_or_dm,
    find_exact_cached_user, ordered_pinned_posts, parse_status_command_arg, remove_pinned_post,
    toggle_gm_peer,
};
use crate::domain::ChannelEntry;

fn make_entry(id: u128, name: &str, label: &str) -> ChannelEntry {
    ChannelEntry {
        channel: Channel {
            id: Uuid::from_u128(id),
            team_id: Some(Uuid::from_u128(1)),
            kind: ChannelType::Public,
            display_name: label.to_owned(),
            name: name.to_owned(),
            header: None,
            purpose: None,
            last_post_at: 0,
            last_root_post_at: 0,
            total_msg_count: 0,
            total_msg_count_root: 0,
            creator_id: None,
            delete_at: 0,
        },
        unread: ChannelUnreadSummary::default(),
        label: label.to_owned(),
        peer_status: None,
        muted: false,
    }
}

#[test]
fn channel_and_switcher_fuzzy_lookup_prefers_exact_and_word_boundaries() {
    let entries = vec![
        make_entry(1, "general", "General"),
        make_entry(2, "test-kompanion", "Test Kompanion"),
        make_entry(3, "ops-alerts", "Ops & Alerts"),
        make_entry(4, "dev-ops", "dev-ops"),
        make_entry(5, "dev", "dev"),
    ];

    let tk = filtered_switcher_entries(&entries, "tk");
    assert_eq!(tk.first().map(|e| e.label.as_str()), Some("Test Kompanion"));
    let multi = filtered_switcher_entries(&entries, "ops alert");
    assert_eq!(multi.len(), 1);
    assert_eq!(multi[0].label, "Ops & Alerts");
    assert_eq!(
        find_channel_by_query(&entries, "dev"),
        Some(Uuid::from_u128(5))
    );
    assert_eq!(
        find_channel_by_query(&entries, "#dev"),
        Some(Uuid::from_u128(5))
    );
    let dev_switcher = filtered_switcher_entries(&entries, "dev");
    assert_eq!(
        dev_switcher.first().map(|e| e.channel.name.as_str()),
        Some("dev")
    );
}

#[test]
fn dm_picker_candidates_includes_me_excludes_deleted_and_ranks_exact_first()
-> Result<(), serde_json::Error> {
    let me_id = Uuid::from_u128(1);
    let me_user: User = serde_json::from_value(json!({
        "id": me_id,
        "username": "alice_me",
        "delete_at": 0,
    }))?;
    let alice: User = serde_json::from_value(json!({
        "id": Uuid::from_u128(2),
        "username": "alice",
        "delete_at": 0,
    }))?;
    let alice2: User = serde_json::from_value(json!({
        "id": Uuid::from_u128(3),
        "username": "alice_smith",
        "delete_at": 0,
    }))?;
    let deleted: User = serde_json::from_value(json!({
        "id": Uuid::from_u128(4),
        "username": "alice_old",
        "delete_at": 100,
    }))?;
    let mut cached = HashMap::new();
    cached.insert(me_user.id, me_user);
    cached.insert(alice2.id, alice2);
    cached.insert(deleted.id, deleted);

    let remote = [alice];
    let candidates = dm_picker_candidates(&remote, &cached, &[], Some(me_id), "@alice");
    assert_eq!(
        candidates
            .iter()
            .map(|c| c.user.username.as_str())
            .collect::<Vec<_>>(),
        vec!["alice", "alice_me", "alice_smith"]
    );
    assert_eq!(find_exact_cached_user(&cached, "@alice_me"), Some(me_id));
    assert_eq!(find_exact_cached_user(&cached, "alice_old"), None);
    Ok(())
}

#[test]
fn self_dm_appears_as_new_dm_in_switcher_until_existing_channel_present()
-> Result<(), serde_json::Error> {
    let me_id = Uuid::from_u128(1);
    let me_user: User = serde_json::from_value(json!({
        "id": me_id,
        "username": "alice_me",
        "delete_at": 0,
    }))?;
    let mut cached = HashMap::new();
    cached.insert(me_id, me_user);

    let switcher_new = filtered_switcher_items(&[], &[], &cached, Some(me_id), "alice_me");
    assert!(matches!(
        switcher_new.as_slice(),
        [SwitcherItem::NewDm(u)] if u.id == me_id
    ));

    let mut self_dm_entry = make_entry(30, &format!("{me_id}__{me_id}"), "alice_me");
    self_dm_entry.channel.kind = ChannelType::Direct;
    let entries = [self_dm_entry];
    assert_eq!(
        existing_dm_for_user(&entries, Some(me_id), me_id),
        Some(entries[0].channel.id)
    );
    let switcher_existing =
        filtered_switcher_items(&entries, &[], &cached, Some(me_id), "alice_me");
    assert!(matches!(
        switcher_existing.as_slice(),
        [SwitcherItem::Channel(e)] if e.channel.id == entries[0].channel.id
    ));
    Ok(())
}

#[test]
fn filtered_switcher_items_ranks_joined_then_unjoined_public_then_new_dm()
-> Result<(), serde_json::Error> {
    let me_id = Uuid::from_u128(1);
    let bob_id = Uuid::from_u128(2);
    let bob: User = serde_json::from_value(json!({
        "id": bob_id,
        "username": "ops_bob",
        "delete_at": 0,
    }))?;
    let mut cached = HashMap::new();
    cached.insert(bob_id, bob);

    let joined_entry = make_entry(10, "ops-core", "Ops Core");
    let entries = [joined_entry.clone()];

    let mut unjoined_public = make_entry(11, "ops-public", "Ops Public").channel;
    unjoined_public.kind = ChannelType::Public;
    let mut unjoined_private = make_entry(12, "ops-secret", "Ops Secret").channel;
    unjoined_private.kind = ChannelType::Private;
    let mut unjoined_archived = make_entry(13, "ops-old", "Ops Old").channel;
    unjoined_archived.kind = ChannelType::Public;
    unjoined_archived.delete_at = 1_700_000_000_000;

    let remote_channels = [
        joined_entry.channel.clone(),
        unjoined_public.clone(),
        unjoined_private,
        unjoined_archived,
    ];

    let items = filtered_switcher_items(&entries, &remote_channels, &cached, Some(me_id), "ops");
    assert_eq!(items.len(), 3);
    assert!(
        matches!(items[0], SwitcherItem::Channel(e) if e.channel.id == joined_entry.channel.id)
    );
    assert!(matches!(items[1], SwitcherItem::UnjoinedChannel(c) if c.id == unjoined_public.id));
    assert!(matches!(items[2], SwitcherItem::NewDm(u) if u.id == bob_id));
    Ok(())
}

#[test]
fn filtered_saved_posts_matches_channel_and_message() -> Result<(), serde_json::Error> {
    let entry = make_entry(10, "release-ops", "Release Ops");
    let post: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(50),
        "channel_id": entry.channel.id,
        "user_id": Uuid::from_u128(2),
        "message": "Deploy checklist ready",
        "create_at": 1_000,
    }))?;
    let users = HashMap::new();
    let channels = vec![entry.channel.clone()];
    let entries = vec![entry];
    let ctx = SavedPostLookupContext {
        channel_entries: &entries,
        channels: &channels,
        me: None,
        users: &users,
    };

    assert_eq!(
        filtered_saved_posts(std::slice::from_ref(&post), "checklist", &ctx).len(),
        1
    );
    assert_eq!(
        filtered_saved_posts(std::slice::from_ref(&post), "release", &ctx).len(),
        1
    );
    assert!(filtered_saved_posts(&[post], "nomatchxyz", &ctx).is_empty());
    Ok(())
}

#[test]
fn filtered_saved_posts_matches_bot_account_override_username() -> Result<(), serde_json::Error> {
    let entry = make_entry(11, "deployments", "Deployments");
    let bot_id = Uuid::from_u128(42);
    let bot_user = User {
        id: bot_id,
        user_id: None,
        username: "ci-bot".to_owned(),
        first_name: None,
        last_name: None,
        nickname: None,
        is_bot: true,
        delete_at: 0,
        public_picture_url: None,
    };
    let post: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(51),
        "channel_id": entry.channel.id,
        "user_id": bot_id,
        "message": "Release v1.2.3 finished",
        "create_at": 2_000,
        "props": {
            "override_username": "Deployer"
        }
    }))?;
    let mut users = HashMap::new();
    users.insert(bot_id, bot_user);
    let channels = vec![entry.channel.clone()];
    let entries = vec![entry];
    let ctx = SavedPostLookupContext {
        channel_entries: &entries,
        channels: &channels,
        me: None,
        users: &users,
    };

    let matched = filtered_saved_posts(std::slice::from_ref(&post), "Deployer", &ctx);
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0].id, post.id);
    Ok(())
}

#[test]
fn parse_status_command_arg_handles_picker_presence_clear_and_unknown() {
    assert_eq!(parse_status_command_arg(""), StatusCommandArg::OpenPicker);
    assert_eq!(
        parse_status_command_arg("   "),
        StatusCommandArg::OpenPicker
    );
    assert_eq!(
        parse_status_command_arg("online"),
        StatusCommandArg::Presence(PresenceState::Online)
    );
    assert_eq!(
        parse_status_command_arg("  AWAY "),
        StatusCommandArg::Presence(PresenceState::Away)
    );
    assert_eq!(
        parse_status_command_arg("dnd"),
        StatusCommandArg::Presence(PresenceState::Dnd)
    );
    assert_eq!(
        parse_status_command_arg("offline"),
        StatusCommandArg::Presence(PresenceState::Offline)
    );
    assert_eq!(
        parse_status_command_arg("clear"),
        StatusCommandArg::ClearCustom
    );
    assert_eq!(
        parse_status_command_arg("UNSET"),
        StatusCommandArg::ClearCustom
    );
    assert_eq!(
        parse_status_command_arg("custom"),
        StatusCommandArg::CustomUsage
    );
    assert_eq!(
        parse_status_command_arg("CUSTOM   "),
        StatusCommandArg::CustomUsage
    );
    assert_eq!(
        parse_status_command_arg("customize"),
        StatusCommandArg::Unknown("customize")
    );
    assert_eq!(
        parse_status_command_arg("  bogus "),
        StatusCommandArg::Unknown("bogus")
    );
}

#[test]
fn parse_status_command_arg_parses_and_clamps_custom_status() {
    assert_eq!(
        parse_status_command_arg(":rocket: Shipping"),
        StatusCommandArg::SetCustom(CustomStatus {
            emoji: "rocket".to_owned(),
            text: "Shipping".to_owned(),
        })
    );
    assert_eq!(
        parse_status_command_arg("custom In a meeting"),
        StatusCommandArg::SetCustom(CustomStatus {
            emoji: "speech_balloon".to_owned(),
            text: "In a meeting".to_owned(),
        })
    );
    assert_eq!(
        parse_status_command_arg("custom :coffee: Break"),
        StatusCommandArg::SetCustom(CustomStatus {
            emoji: "coffee".to_owned(),
            text: "Break".to_owned(),
        })
    );

    let long_emoji = format!(":rocket: {}", "é".repeat(CUSTOM_STATUS_MAX_CHARS + 25));
    assert_eq!(
        parse_status_command_arg(&long_emoji),
        StatusCommandArg::SetCustom(CustomStatus {
            emoji: "rocket".to_owned(),
            text: "é".repeat(CUSTOM_STATUS_MAX_CHARS),
        })
    );

    let long_custom = format!("custom {}", "x".repeat(CUSTOM_STATUS_MAX_CHARS + 10));
    assert_eq!(
        parse_status_command_arg(&long_custom),
        StatusCommandArg::SetCustom(CustomStatus {
            emoji: "speech_balloon".to_owned(),
            text: "x".repeat(CUSTOM_STATUS_MAX_CHARS),
        })
    );
}

#[test]
fn channel_display_target_formats_private_fallback_with_space_matching_entry() {
    let mut entry = make_entry(20, "secret", "secret");
    entry.channel.kind = ChannelType::Private;
    let private_channel = entry.channel.clone();

    assert_eq!(entry.display_target(), "🔒 secret");
    assert_eq!(
        channel_display_target(&[], &[private_channel], entry.channel.id),
        "🔒 secret"
    );
}

#[test]
fn ordered_pinned_posts_sorts_newest_first_excludes_deleted_and_breaks_ties_by_id()
-> Result<(), serde_json::Error> {
    let ch_id = Uuid::from_u128(10);
    let user_id = Uuid::from_u128(20);
    let make_post =
        |id: u128, create_at: u64, delete_at: Option<u64>| -> Result<Post, serde_json::Error> {
            serde_json::from_value(json!({
                "id": Uuid::from_u128(id),
                "channel_id": ch_id,
                "user_id": user_id,
                "message": format!("post {id}"),
                "create_at": create_at,
                "delete_at": delete_at,
                "is_pinned": true,
            }))
        };

    let oldest = make_post(1, 1_000, None)?;
    let tie_low = make_post(2, 2_000, None)?;
    let tie_high = make_post(5, 2_000, None)?;
    let deleted = make_post(4, 3_000, Some(3_500))?;
    let newest = make_post(3, 4_000, Some(0))?;

    let mut posts = BTreeMap::new();
    for post in [&oldest, &tie_low, &tie_high, &deleted, &newest] {
        posts.insert(post.id, post.clone());
    }
    // Deliberately supply an unsorted server order to verify deterministic sorting.
    let list = PostList {
        order: vec![oldest.id, tie_low.id, deleted.id, tie_high.id, newest.id],
        posts,
        next_post_id: None,
        prev_post_id: None,
        has_next: false,
        has_limitation: false,
    };

    let ordered = ordered_pinned_posts(&list);
    let ids: Vec<Uuid> = ordered.iter().map(|p| p.id).collect();
    assert_eq!(ids, vec![newest.id, tie_high.id, tie_low.id, oldest.id]);
    Ok(())
}

fn pinned_test_post(id: u128, channel_id: Uuid, create_at: u64) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(20),
        "message": format!("post {id}"),
        "create_at": create_at,
        "is_pinned": true,
    }))
}

#[test]
fn apply_pinned_post_edit_inserts_updates_sorts_and_ignores_wrong_channel()
-> Result<(), serde_json::Error> {
    let ch = Uuid::from_u128(10);
    let other_ch = Uuid::from_u128(11);
    let mut posts = Vec::new();

    let wrong = pinned_test_post(1, other_ch, 5_000)?;
    assert!(!apply_pinned_post_edit(&mut posts, ch, &wrong));
    assert!(posts.is_empty());

    let oldest = pinned_test_post(1, ch, 1_000)?;
    let tie_low = pinned_test_post(2, ch, 2_000)?;
    let tie_high = pinned_test_post(5, ch, 2_000)?;
    let newest = pinned_test_post(3, ch, 4_000)?;

    for post in [&oldest, &tie_low, &tie_high, &newest] {
        assert!(apply_pinned_post_edit(&mut posts, ch, post));
    }
    let ids: Vec<Uuid> = posts.iter().map(|p| p.id).collect();
    assert_eq!(ids, vec![newest.id, tie_high.id, tie_low.id, oldest.id]);

    let mut edited = tie_low;
    edited.message = "edited body".to_owned();
    assert!(apply_pinned_post_edit(&mut posts, ch, &edited));
    assert_eq!(posts.len(), 4);
    assert_eq!(posts[2].message, "edited body");
    Ok(())
}

#[test]
fn apply_pinned_post_edit_removes_unpinned_deleted_and_ephemeral_posts()
-> Result<(), serde_json::Error> {
    let ch = Uuid::from_u128(10);
    let p1 = pinned_test_post(1, ch, 1_000)?;
    let p2 = pinned_test_post(2, ch, 2_000)?;
    let p3 = pinned_test_post(3, ch, 3_000)?;
    let (p1_id, p2_id) = (p1.id, p2.id);
    let mut posts = vec![p3, p2, p1];

    // Ephemeral post not yet in list is ignored (no-op).
    let mut fresh_ephemeral = pinned_test_post(99, ch, 9_000)?;
    fresh_ephemeral.kind = Some("system_ephemeral".to_owned());
    assert!(!apply_pinned_post_edit(&mut posts, ch, &fresh_ephemeral));
    assert_eq!(posts.len(), 3);

    // Ephemeral update for an existing ID removes it.
    let mut became_ephemeral = pinned_test_post(3, ch, 3_000)?;
    became_ephemeral.kind = Some("system_ephemeral".to_owned());
    assert!(apply_pinned_post_edit(&mut posts, ch, &became_ephemeral));
    assert_eq!(
        posts.iter().map(|p| p.id).collect::<Vec<_>>(),
        vec![p2_id, p1_id]
    );

    // Unpinned post is removed; repeating is a no-op.
    let mut unpinned = pinned_test_post(2, ch, 2_000)?;
    unpinned.is_pinned = false;
    assert!(apply_pinned_post_edit(&mut posts, ch, &unpinned));
    assert!(!apply_pinned_post_edit(&mut posts, ch, &unpinned));
    assert_eq!(posts.iter().map(|p| p.id).collect::<Vec<_>>(), vec![p1_id]);

    // Deleted post is removed even if `is_pinned` is still true.
    let mut deleted = pinned_test_post(1, ch, 1_000)?;
    deleted.delete_at = Some(5_000);
    assert!(apply_pinned_post_edit(&mut posts, ch, &deleted));
    assert!(posts.is_empty());
    Ok(())
}

#[test]
fn remove_pinned_post_respects_channel_guard_and_reports_modification()
-> Result<(), serde_json::Error> {
    let ch = Uuid::from_u128(10);
    let other_ch = Uuid::from_u128(11);
    let p1 = pinned_test_post(1, ch, 1_000)?;
    let p2 = pinned_test_post(2, ch, 2_000)?;
    let (p1_id, p2_id) = (p1.id, p2.id);
    let mut posts = vec![p2, p1];

    assert!(!remove_pinned_post(&mut posts, ch, other_ch, p1_id));
    assert_eq!(posts.len(), 2);

    assert!(!remove_pinned_post(
        &mut posts,
        ch,
        ch,
        Uuid::from_u128(999)
    ));
    assert_eq!(posts.len(), 2);

    assert!(remove_pinned_post(&mut posts, ch, ch, p1_id));
    assert_eq!(posts.iter().map(|p| p.id).collect::<Vec<_>>(), vec![p2_id]);
    assert!(!remove_pinned_post(&mut posts, ch, ch, p1_id));
    Ok(())
}

fn make_server(id: u128, subdomain: &str, display_name: &str) -> Server {
    Server {
        id: Uuid::from_u128(id),
        name: Subdomain::parse(subdomain).unwrap_or_else(|_| unreachable!()),
        display_name: display_name.to_owned(),
        team_id: Some(Uuid::from_u128(id)),
        description: None,
        product_id: None,
        account_id: None,
        pack_name: None,
        user_id: None,
        role: None,
        status: None,
        badges: None,
        user: None,
    }
}

#[test]
fn filtered_servers_preserves_order_when_empty_and_ranks_exact_first() {
    let servers = vec![
        make_server(1, "acme-ops", "Acme Ops"),
        make_server(2, "acme", "Acme Corp"),
        make_server(3, "beta", "Beta Team"),
    ];

    let all: Vec<&str> = filtered_servers(&servers, "   ")
        .into_iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(all, vec!["acme-ops", "acme", "beta"]);

    let acme: Vec<&str> = filtered_servers(&servers, "acme")
        .into_iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(acme, vec!["acme", "acme-ops"]);

    let by_display: Vec<&str> = filtered_servers(&servers, "Beta Team")
        .into_iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(by_display, vec!["beta"]);

    assert!(filtered_servers(&servers, "nomatch").is_empty());
}

#[test]
fn find_channel_or_dm_routes_hash_and_at_prefixes_exclusively() {
    let (me_id, alice_id) = (Uuid::from_u128(1), Uuid::from_u128(2));
    let mut dm_entry = make_entry(10, &format!("{me_id}__{alice_id}"), "Alice");
    dm_entry.channel.kind = ChannelType::Direct;
    let ch_with_at = make_entry(11, "team-alice", "@Alice Team");
    let general = make_entry(12, "general", "General");
    let (dm_id, gen_id) = (dm_entry.channel.id, general.channel.id);
    let dm_only = vec![dm_entry.clone()];
    let entries = vec![ch_with_at, dm_entry, general];
    let users = HashMap::from([(
        alice_id,
        User {
            id: alice_id,
            user_id: None,
            username: "alice".to_owned(),
            first_name: Some("Alice".to_owned()),
            last_name: None,
            nickname: None,
            is_bot: false,
            delete_at: 0,
            public_picture_url: None,
        },
    )]);

    // `@alice` exclusively matches Alice's DM even when a channel label contains "@Alice".
    for (list, query, expected) in [
        (&entries, "@alice", Some(dm_id)),
        (&entries, "@general", None),
        (&dm_only, "#alice", None),
        (&entries, "#general", Some(gen_id)),
        (&entries, "general", Some(gen_id)),
        (&dm_only, "alice", Some(dm_id)),
        (&entries, "  ", None),
    ] {
        assert_eq!(
            find_channel_or_dm(list, &users, Some(me_id), query),
            expected,
            "query={query:?}"
        );
    }
}

#[test]
fn existing_dm_in_channels_matches_peer_and_self_dm_only() {
    let (me_id, alice_id, bob_id) = (
        Uuid::from_u128(10),
        Uuid::from_u128(11),
        Uuid::from_u128(12),
    );
    let mut dm_alice = make_entry(100, &format!("{me_id}__{alice_id}"), "").channel;
    dm_alice.kind = ChannelType::Direct;
    let mut self_dm = make_entry(101, &format!("{me_id}__{me_id}"), "").channel;
    self_dm.kind = ChannelType::Direct;
    let mut gm = make_entry(102, &format!("{me_id}__{bob_id}"), "gm").channel;
    gm.kind = ChannelType::Group;
    let public = make_entry(103, "general", "General").channel;

    let channels = [dm_alice.clone(), self_dm.clone(), gm, public];
    assert_eq!(
        existing_dm_in_channels(&channels, Some(me_id), alice_id),
        Some(dm_alice.id)
    );
    assert_eq!(
        existing_dm_in_channels(&channels, Some(me_id), me_id),
        Some(self_dm.id)
    );
    assert_eq!(
        existing_dm_in_channels(&channels, Some(me_id), bob_id),
        None
    );
    assert_eq!(existing_dm_in_channels(&channels, None, alice_id), None);
}

#[test]
fn toggle_gm_peer_enforces_add_remove_self_and_max_limit() {
    let me_id = Uuid::from_u128(1);
    let mut selected = Vec::new();

    assert_eq!(
        toggle_gm_peer(&mut selected, me_id, Some(me_id)),
        ToggleGmPeerOutcome::SelfNotAllowed
    );
    assert_eq!(selected, Vec::<Uuid>::new());

    for idx in 2..=8_u128 {
        assert_eq!(
            toggle_gm_peer(&mut selected, Uuid::from_u128(idx), Some(me_id)),
            ToggleGmPeerOutcome::Added
        );
    }
    assert_eq!(selected.len(), crate::model::MAX_GM_PEERS);

    let eighth = Uuid::from_u128(9);
    assert_eq!(
        toggle_gm_peer(&mut selected, eighth, Some(me_id)),
        ToggleGmPeerOutcome::LimitReached
    );
    assert_eq!(selected.len(), crate::model::MAX_GM_PEERS);

    let third = Uuid::from_u128(4);
    assert_eq!(
        toggle_gm_peer(&mut selected, third, Some(me_id)),
        ToggleGmPeerOutcome::Removed
    );
    assert_eq!(selected.len(), crate::model::MAX_GM_PEERS - 1);
    assert!(!selected.contains(&third));

    assert_eq!(
        toggle_gm_peer(&mut selected, eighth, Some(me_id)),
        ToggleGmPeerOutcome::Added
    );
    assert_eq!(selected.len(), crate::model::MAX_GM_PEERS);
}

#[test]
fn build_gm_participant_ids_prepends_me_and_deduplicates_preserving_order() {
    let me = Uuid::from_u128(1);
    let a = Uuid::from_u128(2);
    let b = Uuid::from_u128(3);
    let c = Uuid::from_u128(4);

    assert_eq!(
        build_gm_participant_ids(me, &[a, me, b, a, c, b]),
        vec![me, a, b, c]
    );
}

fn make_gm_channel(
    id: u128,
    name: &str,
    display: &str,
    last_post_at: u64,
    delete_at: u64,
) -> Channel {
    let mut ch = make_entry(id, name, display).channel;
    ch.kind = ChannelType::Group;
    ch.last_post_at = last_post_at;
    ch.delete_at = delete_at;
    ch
}

#[test]
fn dm_picker_items_merges_dedups_ranks_and_gates_group_messages() -> Result<(), serde_json::Error> {
    let alice: User =
        serde_json::from_value(json!({ "id": Uuid::from_u128(2), "username": "alice" }))?;
    let cached = HashMap::from([(alice.id, alice)]);
    let gm_recent = make_gm_channel(20, "gm-recent", "alice, bob", 500, 0);
    let gm_older = make_gm_channel(21, "gm-older", "alice, carol", 100, 0);
    let gm_archived = make_gm_channel(22, "gm-archived", "alice, dave", 900, 1_700_000_000_000);
    let gm_remote_only = make_gm_channel(23, "gm-remote", "alice, eve", 300, 0);
    let public_ch = make_entry(24, "alice-public", "alice public").channel;

    let remote_groups = [gm_recent.clone(), gm_remote_only];
    let local_channels = [gm_recent, gm_older, gm_archived, public_ch];
    let ctx = DmPickerLookupContext {
        remote_users: &[],
        cached_users: &cached,
        entries: &[],
        remote_groups: &remote_groups,
        local_channels: &local_channels,
        me_id: Some(Uuid::from_u128(1)),
    };

    let gm_ids: Vec<Uuid> = dm_picker_items(&ctx, "", true)
        .into_iter()
        .filter_map(|item| match item {
            DmPickerItem::GroupMessage(ch) => Some(ch.id),
            DmPickerItem::User(_) => None,
        })
        .collect();
    assert_eq!(
        gm_ids,
        vec![
            Uuid::from_u128(20),
            Uuid::from_u128(23),
            Uuid::from_u128(21)
        ]
    );
    assert!(matches!(
        dm_picker_items(&ctx, "eve", true).as_slice(),
        [DmPickerItem::GroupMessage(ch)] if ch.id == Uuid::from_u128(23)
    ));
    assert!(
        dm_picker_items(&ctx, "", false)
            .iter()
            .all(|item| matches!(item, DmPickerItem::User(_)))
    );
    Ok(())
}
