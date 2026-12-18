use std::collections::HashMap;

use kerm_chat_api::models::{
    channel::{Channel, ChannelType, ChannelUnreadSummary},
    post::Post,
    user::{CustomStatus, User},
};
use serde_json::json;
use uuid::Uuid;

use super::{
    SavedPostLookupContext, dm_picker_candidates, filtered_saved_posts, filtered_switcher_entries,
    find_channel_by_query, parse_custom_status_arg,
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
fn dm_picker_candidates_excludes_me_and_deleted_and_ranks_exact_first()
-> Result<(), serde_json::Error> {
    let me_id = Uuid::from_u128(1);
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
    cached.insert(alice2.id, alice2);
    cached.insert(deleted.id, deleted);

    let remote = [alice];
    let candidates = dm_picker_candidates(&remote, &cached, &[], Some(me_id), "@alice");
    assert_eq!(
        candidates
            .iter()
            .map(|c| c.user.username.as_str())
            .collect::<Vec<_>>(),
        vec!["alice", "alice_smith"]
    );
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
fn parse_custom_status_arg_handles_custom_prefix_and_emoji_shorthand() {
    assert_eq!(
        parse_custom_status_arg(":rocket: Shipping"),
        Some(CustomStatus {
            emoji: "rocket".to_owned(),
            text: "Shipping".to_owned(),
        })
    );
    assert_eq!(
        parse_custom_status_arg("custom In a meeting"),
        Some(CustomStatus {
            emoji: "speech_balloon".to_owned(),
            text: "In a meeting".to_owned(),
        })
    );
    assert_eq!(parse_custom_status_arg("online"), None);
}
