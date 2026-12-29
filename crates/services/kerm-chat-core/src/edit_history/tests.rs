use std::collections::BTreeMap;

use kerm_chat_api::models::{
    channel::{Channel, ChannelType},
    post::{EPHEMERAL_POST_TYPE, Post},
};
use uuid::Uuid;

use super::{
    DiffTag, EditHistoryBlockReason, EditHistoryEligibility, PostRevision, RevisionDiff,
    can_restore_revision, check_edit_history_eligibility, compute_revision_diff,
    normalize_edit_history, previous_revision,
};

fn channel_fixture(id: u128, delete_at: u64) -> Channel {
    Channel {
        id: Uuid::from_u128(id),
        team_id: Some(Uuid::from_u128(1)),
        kind: ChannelType::Public,
        display_name: "General".to_owned(),
        name: "general".to_owned(),
        header: None,
        purpose: None,
        last_post_at: 0,
        last_root_post_at: 0,
        total_msg_count: 0,
        total_msg_count_root: 0,
        creator_id: None,
        delete_at,
    }
}

fn post_fixture(
    id: u128,
    channel_id: u128,
    message: &str,
    create_at: u64,
    edit_at: Option<u64>,
) -> Post {
    Post {
        id: Uuid::from_u128(id),
        channel_id: Uuid::from_u128(channel_id),
        user_id: Uuid::from_u128(99),
        root_id: None,
        original_id: None,
        message: message.to_owned(),
        kind: None,
        create_at,
        update_at: None,
        edit_at,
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
fn eligibility_blocks_ephemeral_system_deleted_and_unedited_posts() {
    let mut ephemeral = post_fixture(1, 10, "only you", 1_000, Some(2_000));
    ephemeral.kind = Some(EPHEMERAL_POST_TYPE.to_owned());
    assert_eq!(
        check_edit_history_eligibility(&ephemeral),
        EditHistoryEligibility::Blocked(EditHistoryBlockReason::EphemeralPost)
    );

    let mut system = post_fixture(2, 10, "joined", 1_000, Some(2_000));
    system.kind = Some("system_join_channel".to_owned());
    assert_eq!(
        check_edit_history_eligibility(&system),
        EditHistoryEligibility::Blocked(EditHistoryBlockReason::SystemPost)
    );

    let mut deleted = post_fixture(3, 10, "gone", 1_000, Some(2_000));
    deleted.delete_at = Some(3_000);
    assert_eq!(
        check_edit_history_eligibility(&deleted),
        EditHistoryEligibility::Blocked(EditHistoryBlockReason::DeletedPost)
    );

    let unedited_none = post_fixture(4, 10, "plain", 1_000, None);
    assert_eq!(
        check_edit_history_eligibility(&unedited_none),
        EditHistoryEligibility::Blocked(EditHistoryBlockReason::NotEdited)
    );

    let unedited_zero = post_fixture(5, 10, "plain", 1_000, Some(0));
    assert_eq!(
        check_edit_history_eligibility(&unedited_zero),
        EditHistoryEligibility::Blocked(EditHistoryBlockReason::NotEdited)
    );

    let edited = post_fixture(6, 10, "edited", 1_000, Some(2_500));
    assert_eq!(
        check_edit_history_eligibility(&edited),
        EditHistoryEligibility::Allowed {
            post_id: Uuid::from_u128(6),
            channel_id: Uuid::from_u128(10),
        }
    );
}

#[test]
fn can_restore_revision_respects_current_preview_and_archived_channel() {
    let active_channel = channel_fixture(10, 0);
    let archived_channel = channel_fixture(11, 1_700_000_000_000);

    let current = PostRevision {
        id: Uuid::from_u128(1),
        version_number: 2,
        is_current: true,
        timestamp_ms: 2_000,
        message: "v2".to_owned(),
        post: post_fixture(1, 10, "v2", 1_000, Some(2_000)),
    };
    let historical = PostRevision {
        id: Uuid::from_u128(2),
        version_number: 1,
        is_current: false,
        timestamp_ms: 1_000,
        message: "v1".to_owned(),
        post: post_fixture(2, 10, "v1", 1_000, None),
    };

    assert!(!can_restore_revision(
        &current,
        Some(&active_channel),
        false
    ));
    assert!(can_restore_revision(
        &historical,
        Some(&active_channel),
        false
    ));
    assert!(can_restore_revision(&historical, None, false));
    assert!(!can_restore_revision(
        &historical,
        Some(&active_channel),
        true
    ));
    assert!(!can_restore_revision(
        &historical,
        Some(&archived_channel),
        false
    ));
}

#[test]
fn normalize_edit_history_handles_empty_input() {
    assert!(normalize_edit_history(Uuid::from_u128(1), Vec::new()).is_empty());
}

#[test]
fn normalize_edit_history_sorts_deduplicates_and_numbers_versions() {
    let target_id = Uuid::from_u128(100);
    let v1 = post_fixture(101, 10, "original", 1_000, None);
    let v2 = post_fixture(102, 10, "second edit", 1_000, Some(2_000));
    let v2_dup = post_fixture(102, 10, "duplicate ignored", 1_000, Some(9_999));
    let v3_current = post_fixture(100, 10, "current body", 1_000, Some(3_000));

    let revisions = normalize_edit_history(target_id, vec![v1, v2, v2_dup, v3_current]);
    assert_eq!(revisions.len(), 3);

    assert_eq!(revisions[0].id, target_id);
    assert_eq!(revisions[0].version_number, 3);
    assert!(revisions[0].is_current);
    assert_eq!(revisions[0].timestamp_ms, 3_000);
    assert_eq!(revisions[0].message, "current body");

    assert_eq!(revisions[1].id, Uuid::from_u128(102));
    assert_eq!(revisions[1].version_number, 2);
    assert!(!revisions[1].is_current);
    assert_eq!(revisions[1].timestamp_ms, 2_000);
    assert_eq!(revisions[1].message, "second edit");

    assert_eq!(revisions[2].id, Uuid::from_u128(101));
    assert_eq!(revisions[2].version_number, 1);
    assert!(!revisions[2].is_current);
    assert_eq!(revisions[2].timestamp_ms, 1_000);
    assert_eq!(revisions[2].message, "original");
}

#[test]
fn normalize_edit_history_places_target_first_and_falls_back_when_absent() {
    let target_id = Uuid::from_u128(100);
    let older_target = post_fixture(100, 10, "target", 1_000, Some(1_500));
    let newer_other = post_fixture(102, 10, "other", 1_000, Some(5_000));
    let with_target = normalize_edit_history(target_id, vec![newer_other, older_target]);
    assert_eq!(with_target[0].id, target_id);
    assert!(with_target[0].is_current);
    assert!(!with_target[1].is_current);

    let tie_a = post_fixture(201, 10, "a", 1_000, Some(2_000));
    let tie_b = post_fixture(202, 10, "b", 1_000, Some(2_000));
    let without_target = normalize_edit_history(Uuid::from_u128(999), vec![tie_a, tie_b]);
    assert_eq!(without_target[0].id, Uuid::from_u128(202));
    assert!(without_target[0].is_current);
    assert_eq!(without_target[1].id, Uuid::from_u128(201));
    assert!(!without_target[1].is_current);
}

#[test]
fn previous_revision_walks_newest_first_slice() {
    let target_id = Uuid::from_u128(100);
    let revisions = normalize_edit_history(
        target_id,
        vec![
            post_fixture(101, 10, "v1", 1_000, None),
            post_fixture(102, 10, "v2", 1_000, Some(2_000)),
            post_fixture(100, 10, "v3", 1_000, Some(3_000)),
        ],
    );

    assert_eq!(
        previous_revision(&revisions, 0).map(|rev| rev.version_number),
        Some(2)
    );
    assert_eq!(
        previous_revision(&revisions, 1).map(|rev| rev.version_number),
        Some(1)
    );
    assert!(previous_revision(&revisions, 2).is_none());
    assert!(previous_revision(&revisions, 99).is_none());
}

#[test]
fn compute_revision_diff_handles_identical_empty_add_and_delete() {
    let empty = compute_revision_diff("", "");
    assert_eq!(empty, RevisionDiff::default());

    let identical = compute_revision_diff("line one\nline two", "line one\nline two");
    assert_eq!(identical.additions, 0);
    assert_eq!(identical.deletions, 0);
    assert_eq!(identical.lines.len(), 2);
    assert!(identical.lines.iter().all(|l| l.tag == DiffTag::Equal));

    let added = compute_revision_diff("", "alpha\nbeta");
    assert_eq!(added.additions, 2);
    assert_eq!(added.deletions, 0);
    assert!(added.lines.iter().all(|l| l.tag == DiffTag::Insert));

    let deleted = compute_revision_diff("alpha\nbeta", "");
    assert_eq!(deleted.additions, 0);
    assert_eq!(deleted.deletions, 2);
    assert!(deleted.lines.iter().all(|l| l.tag == DiffTag::Delete));
}

#[test]
fn compute_revision_diff_produces_inline_emphasis_and_strips_crlf() {
    let prev = "keep me\r\nhello world\r\nfooter\r\n";
    let next = "keep me\r\nhello kerm\r\nfooter\r\n";

    let diff = compute_revision_diff(prev, next);
    assert_eq!(diff.additions, 1);
    assert_eq!(diff.deletions, 1);
    assert_eq!(diff.lines.len(), 4);
    assert_eq!(diff.lines[0].tag, DiffTag::Equal);
    assert_eq!(diff.lines[1].tag, DiffTag::Delete);
    assert_eq!(diff.lines[2].tag, DiffTag::Insert);
    assert_eq!(diff.lines[3].tag, DiffTag::Equal);

    for line in &diff.lines {
        for span in &line.spans {
            assert!(
                !span.text.contains('\r') && !span.text.contains('\n'),
                "line ending leaked into span: {:?}",
                span.text
            );
        }
    }

    assert!(
        diff.lines[1]
            .spans
            .iter()
            .any(|s| s.emphasized && s.text.contains("world")),
        "expected deleted word to be emphasized: {:?}",
        diff.lines[1].spans
    );
    assert!(
        diff.lines[2]
            .spans
            .iter()
            .any(|s| s.emphasized && s.text.contains("kerm")),
        "expected inserted word to be emphasized: {:?}",
        diff.lines[2].spans
    );
    assert!(
        diff.lines[2]
            .spans
            .iter()
            .any(|s| !s.emphasized && s.text.contains("hello")),
        "expected unchanged prefix to stay unemphasized: {:?}",
        diff.lines[2].spans
    );
}
