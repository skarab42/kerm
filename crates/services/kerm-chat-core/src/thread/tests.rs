use std::collections::BTreeMap;

use kerm_chat_api::models::post::{Post, PostList};
use serde_json::json;
use uuid::Uuid;

use super::{MAX_PENDING_SELECT_PAGES, ThreadSession, ThreadUpsertOutcome};
use crate::{domain::PaginationState, messages::PostBuffer};

fn make_post(
    id: u128,
    channel_id: Uuid,
    root_id: Option<Uuid>,
    create_at: u64,
    message: &str,
) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(99),
        "root_id": root_id,
        "message": message,
        "create_at": create_at,
    }))
}

fn post_list(posts: Vec<Post>, has_next: bool) -> PostList {
    let order = posts.iter().map(|p| p.id).collect();
    let map: BTreeMap<Uuid, Post> = posts.into_iter().map(|p| (p.id, p)).collect();
    PostList {
        order,
        posts: map,
        next_post_id: None,
        prev_post_id: None,
        has_next,
        has_limitation: false,
    }
}

#[test]
fn apply_page_merges_and_tracks_watermark() -> Result<(), serde_json::Error> {
    let ch = Uuid::from_u128(1);
    let root = make_post(10, ch, None, 100, "root")?;
    let r1 = make_post(11, ch, Some(root.id), 200, "reply 1")?;
    let r2 = make_post(12, ch, Some(root.id), 300, "reply 2")?;

    let mut session = ThreadSession::new(ch, root.id, 1);
    let mut buf = PostBuffer::with_posts(vec![root.clone()]);
    session.pending_select_post_id = Some(r2.id);

    let selected = session.apply_page(
        &mut buf,
        post_list(vec![root.clone(), r2.clone()], true),
        false,
    );
    assert_eq!(selected, Some(r2.id));
    assert!(!session.loading);
    assert_eq!(session.pagination, PaginationState::HasMore);
    assert_eq!(session.oldest_reply_id, Some(r2.id));
    assert_eq!(session.next_mark_read_timestamp(&buf), Some(300));
    assert_eq!(session.next_mark_read_timestamp(&buf), None);

    assert_eq!(session.begin_older_page(2), Some(r2.id));
    let _ = session.apply_page(&mut buf, post_list(vec![r1.clone()], false), true);
    assert_eq!(session.pagination, PaginationState::Exhausted);
    assert_eq!(session.oldest_reply_id, Some(r1.id));
    assert_eq!(
        buf.posts.iter().map(|p| p.id).collect::<Vec<_>>(),
        vec![root.id, r1.id, r2.id]
    );
    Ok(())
}

#[test]
fn pending_select_budget_stops_at_cap() {
    let ch = Uuid::from_u128(1);
    let root_id = Uuid::from_u128(10);
    let mut session = ThreadSession::new(ch, root_id, 1);
    session.pagination = PaginationState::HasMore;
    session.pending_select_post_id = Some(Uuid::from_u128(999));

    for _ in 0..MAX_PENDING_SELECT_PAGES {
        assert!(session.advance_pending_select_page());
    }
    assert!(!session.advance_pending_select_page());
    assert_eq!(session.pending_select_post_id, None);
}

#[test]
fn upsert_post_handles_insert_update_delete_and_root_delete() -> Result<(), serde_json::Error> {
    let ch = Uuid::from_u128(1);
    let mut root = make_post(10, ch, None, 100, "root")?;
    let mut r1 = make_post(11, ch, Some(root.id), 200, "reply")?;
    let mut session = ThreadSession::new(ch, root.id, 1);
    let mut buf = PostBuffer::with_posts(vec![root.clone()]);

    assert_eq!(
        session.upsert_post(&mut buf, r1.clone()),
        ThreadUpsertOutcome::Inserted
    );
    assert_eq!(session.oldest_reply_id, Some(r1.id));
    r1.message = "edited".to_owned();
    assert_eq!(
        session.upsert_post(&mut buf, r1.clone()),
        ThreadUpsertOutcome::Updated
    );
    assert_eq!(session.oldest_reply_id, Some(r1.id));
    r1.delete_at = Some(500);
    assert_eq!(
        session.upsert_post(&mut buf, r1),
        ThreadUpsertOutcome::Deleted
    );
    assert_eq!(session.oldest_reply_id, None);
    root.delete_at = Some(600);
    assert_eq!(
        session.upsert_post(&mut buf, root),
        ThreadUpsertOutcome::RootDeleted
    );
    Ok(())
}

#[test]
fn upsert_post_syncs_oldest_reply_id_on_first_insert_and_oldest_delete()
-> Result<(), serde_json::Error> {
    let ch = Uuid::from_u128(1);
    let root = make_post(10, ch, None, 100, "root")?;
    let mut r1 = make_post(11, ch, Some(root.id), 200, "reply 1")?;
    let mut r2 = make_post(12, ch, Some(root.id), 300, "reply 2")?;
    let mut session = ThreadSession::new(ch, root.id, 1);
    let mut buf = PostBuffer::with_posts(vec![root]);

    assert_eq!(session.oldest_reply_id, None);

    assert_eq!(
        session.upsert_post(&mut buf, r1.clone()),
        ThreadUpsertOutcome::Inserted
    );
    assert_eq!(session.oldest_reply_id, Some(r1.id));

    assert_eq!(
        session.upsert_post(&mut buf, r2.clone()),
        ThreadUpsertOutcome::Inserted
    );
    assert_eq!(session.oldest_reply_id, Some(r1.id));

    r1.delete_at = Some(400);
    assert_eq!(
        session.upsert_post(&mut buf, r1),
        ThreadUpsertOutcome::Deleted
    );
    assert_eq!(session.oldest_reply_id, Some(r2.id));

    r2.delete_at = Some(500);
    assert_eq!(
        session.upsert_post(&mut buf, r2),
        ThreadUpsertOutcome::Deleted
    );
    assert_eq!(session.oldest_reply_id, None);
    Ok(())
}

#[test]
fn remove_reply_updates_oldest_reply_id_and_ignores_root() -> Result<(), serde_json::Error> {
    let ch = Uuid::from_u128(1);
    let root = make_post(10, ch, None, 100, "root")?;
    let r1 = make_post(11, ch, Some(root.id), 200, "reply 1")?;
    let r2 = make_post(12, ch, Some(root.id), 300, "reply 2")?;
    let mut session = ThreadSession::new(ch, root.id, 1);
    let mut buf = PostBuffer::with_posts(vec![root.clone()]);

    let _ = session.upsert_post(&mut buf, r1.clone());
    let _ = session.upsert_post(&mut buf, r2.clone());
    assert_eq!(session.oldest_reply_id, Some(r1.id));

    assert!(!session.remove_reply(&mut buf, root.id));
    assert_eq!(session.oldest_reply_id, Some(r1.id));

    assert!(session.remove_reply(&mut buf, r1.id));
    assert_eq!(session.oldest_reply_id, Some(r2.id));
    assert!(!buf.posts.iter().any(|p| p.id == r1.id));

    assert!(session.remove_reply(&mut buf, r2.id));
    assert_eq!(session.oldest_reply_id, None);
    assert!(!session.remove_reply(&mut buf, r2.id));
    Ok(())
}
