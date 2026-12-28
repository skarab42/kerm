use std::collections::BTreeMap;

use kerm_chat_api::models::{
    channel::{Channel, ChannelType, ChannelUnreadSummary},
    post::{EPHEMERAL_POST_TYPE, Post, WRANGLER_POST_TYPE},
};
use uuid::Uuid;

use super::{
    MoveThreadBlockReason, MoveThreadEligibility, build_move_thread_preview_summary,
    check_move_thread_eligibility, filtered_move_thread_targets,
};
use crate::domain::ChannelEntry;

fn channel_fixture(id: u128, kind: ChannelType, name: &str, display_name: &str) -> Channel {
    Channel {
        id: Uuid::from_u128(id),
        team_id: Some(Uuid::from_u128(1)),
        kind,
        display_name: display_name.to_owned(),
        name: name.to_owned(),
        header: None,
        purpose: None,
        last_post_at: 0,
        last_root_post_at: 0,
        total_msg_count: 0,
        total_msg_count_root: 0,
        creator_id: None,
        delete_at: 0,
    }
}

fn entry_fixture(channel: Channel, label: &str) -> ChannelEntry {
    ChannelEntry {
        channel,
        unread: ChannelUnreadSummary::default(),
        label: label.to_owned(),
        peer_status: None,
        muted: false,
    }
}

fn post_fixture(id: u128, channel_id: u128, root_id: Option<u128>, message: &str) -> Post {
    Post {
        id: Uuid::from_u128(id),
        channel_id: Uuid::from_u128(channel_id),
        user_id: Uuid::from_u128(99),
        root_id: root_id.map(Uuid::from_u128),
        original_id: None,
        message: message.to_owned(),
        kind: None,
        create_at: 1_700_000_000_000,
        update_at: None,
        edit_at: None,
        delete_at: None,
        is_pinned: false,
        reply_count: 0,
        last_reply_at: None,
        file_ids: Vec::new(),
        props: BTreeMap::new(),
        metadata: None,
    }
}

#[test]
fn eligibility_blocks_ephemeral_system_wrangler_and_deleted_posts() {
    let public_ch = channel_fixture(10, ChannelType::Public, "general", "General");

    let mut ephemeral = post_fixture(1, 10, None, "only visible to you");
    ephemeral.kind = Some(EPHEMERAL_POST_TYPE.to_owned());
    assert_eq!(
        check_move_thread_eligibility(&ephemeral, Some(&public_ch)),
        MoveThreadEligibility::Blocked(MoveThreadBlockReason::EphemeralPost)
    );

    let mut system = post_fixture(2, 10, None, "joined the channel");
    system.kind = Some("system_join_channel".to_owned());
    assert_eq!(
        check_move_thread_eligibility(&system, Some(&public_ch)),
        MoveThreadEligibility::Blocked(MoveThreadBlockReason::SystemPost)
    );

    let mut wrangler = post_fixture(3, 10, None, "thread moved");
    wrangler.kind = Some(WRANGLER_POST_TYPE.to_owned());
    assert_eq!(
        check_move_thread_eligibility(&wrangler, Some(&public_ch)),
        MoveThreadEligibility::Blocked(MoveThreadBlockReason::SystemPost)
    );

    let mut deleted = post_fixture(4, 10, None, "deleted body");
    deleted.delete_at = Some(1_700_000_000_500);
    assert_eq!(
        check_move_thread_eligibility(&deleted, Some(&public_ch)),
        MoveThreadEligibility::Blocked(MoveThreadBlockReason::DeletedPost)
    );
}

#[test]
fn eligibility_blocks_missing_dm_gm_and_archived_channels() {
    let post = post_fixture(10, 10, None, "hello");
    assert_eq!(
        check_move_thread_eligibility(&post, None),
        MoveThreadEligibility::Blocked(MoveThreadBlockReason::ChannelUnavailable)
    );

    let dm = channel_fixture(11, ChannelType::Direct, "u1__u2", "Alice");
    assert_eq!(
        check_move_thread_eligibility(&post, Some(&dm)),
        MoveThreadEligibility::Blocked(MoveThreadBlockReason::DirectOrGroupChannel)
    );

    let gm = channel_fixture(12, ChannelType::Group, "gm-hash", "Alice, Bob");
    assert_eq!(
        check_move_thread_eligibility(&post, Some(&gm)),
        MoveThreadEligibility::Blocked(MoveThreadBlockReason::DirectOrGroupChannel)
    );

    let mut archived_pub = channel_fixture(13, ChannelType::Public, "old-pub", "Old Public");
    archived_pub.delete_at = 1_700_000_000_000;
    assert_eq!(
        check_move_thread_eligibility(&post, Some(&archived_pub)),
        MoveThreadEligibility::Blocked(MoveThreadBlockReason::ArchivedChannel)
    );

    let mut archived_priv = channel_fixture(14, ChannelType::Private, "old-priv", "Old Private");
    archived_priv.delete_at = 1_700_000_000_000;
    assert_eq!(
        check_move_thread_eligibility(&post, Some(&archived_priv)),
        MoveThreadEligibility::Blocked(MoveThreadBlockReason::ArchivedChannel)
    );
}

#[test]
fn eligibility_allows_root_and_reply_posts_in_active_public_or_private_channels() {
    let public_ch = channel_fixture(10, ChannelType::Public, "general", "General");
    let private_ch = channel_fixture(20, ChannelType::Private, "ops-slug", "   ");

    let root_post = post_fixture(100, 10, None, "root message");
    assert_eq!(
        check_move_thread_eligibility(&root_post, Some(&public_ch)),
        MoveThreadEligibility::Allowed {
            root_post_id: root_post.id,
            source_channel_id: public_ch.id,
            source_channel_name: "General".to_owned(),
        }
    );

    let reply_post = post_fixture(101, 20, Some(100), "reply message");
    assert_eq!(
        check_move_thread_eligibility(&reply_post, Some(&private_ch)),
        MoveThreadEligibility::Allowed {
            root_post_id: Uuid::from_u128(100),
            source_channel_id: private_ch.id,
            source_channel_name: "ops-slug".to_owned(),
        }
    );
}

#[test]
fn filtered_targets_excludes_source_dms_gms_archived_and_applies_query() {
    let source = channel_fixture(10, ChannelType::Public, "general", "General");
    let target_pub = channel_fixture(11, ChannelType::Public, "engineering", "Engineering");
    let target_priv = channel_fixture(12, ChannelType::Private, "ops-private", "Ops Private");
    let mut archived_pub = channel_fixture(13, ChannelType::Public, "old-eng", "Old Engineering");
    archived_pub.delete_at = 1_700_000_000_000;
    let dm = channel_fixture(14, ChannelType::Direct, "u1__u2", "alice");
    let gm = channel_fixture(15, ChannelType::Group, "gm-hash", "alice, bob");

    let entries = vec![
        entry_fixture(source.clone(), "General"),
        entry_fixture(target_pub.clone(), "Engineering"),
        entry_fixture(target_priv.clone(), "Ops Private"),
        entry_fixture(archived_pub, "Old Engineering"),
        entry_fixture(dm, "alice"),
        entry_fixture(gm, "alice, bob"),
    ];

    let all: Vec<Uuid> = filtered_move_thread_targets(source.id, &entries, "")
        .into_iter()
        .map(|entry| entry.channel.id)
        .collect();
    assert_eq!(all, vec![target_pub.id, target_priv.id]);

    let queried: Vec<Uuid> = filtered_move_thread_targets(source.id, &entries, "ops")
        .into_iter()
        .map(|entry| entry.channel.id)
        .collect();
    assert_eq!(queried, vec![target_priv.id]);

    let dm_query = filtered_move_thread_targets(source.id, &entries, "alice");
    assert!(dm_query.is_empty());

    let post = post_fixture(102, 10, None, "  Thread summary  ");
    assert_eq!(build_move_thread_preview_summary(&post), "Thread summary");
}
