use std::collections::BTreeMap;

use kerm_chat_api::models::post::{EPHEMERAL_POST_TYPE, Post, PostList};
use serde_json::json;
use uuid::Uuid;

use super::{
    MAX_PENDING_SELECT_PAGES, MAX_THREAD_POSTS_BUFFER, ThreadSession, ThreadUpsertOutcome,
};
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

#[test]
fn apply_page_refresh_retains_ephemeral_thread_posts() -> Result<(), serde_json::Error> {
    let ch = Uuid::from_u128(1);
    let root = make_post(10, ch, None, 100, "root")?;
    let r1 = make_post(11, ch, Some(root.id), 200, "reply 1")?;
    let mut eph = make_post(12, ch, Some(root.id), 250, "ephemeral reply")?;
    eph.kind = Some(EPHEMERAL_POST_TYPE.to_owned());
    let r2 = make_post(13, ch, Some(root.id), 300, "reply 2")?;

    let mut session = ThreadSession::new(ch, root.id, 1);
    let mut buf = PostBuffer::with_posts(vec![root.clone(), r1.clone(), eph.clone()]);

    let _ = session.apply_page(
        &mut buf,
        post_list(vec![root.clone(), r1, r2.clone()], false),
        false,
    );
    assert_eq!(
        buf.posts.iter().map(|p| p.id).collect::<Vec<_>>(),
        vec![root.id, Uuid::from_u128(11), eph.id, r2.id]
    );
    Ok(())
}

#[test]
fn thread_session_ignores_ephemeral_posts_for_count_cursor_and_read_watermark()
-> Result<(), serde_json::Error> {
    let ch = Uuid::from_u128(1);
    let root = make_post(10, ch, None, 100, "root")?;
    let mut eph_early = make_post(11, ch, Some(root.id), 150, "early ephemeral")?;
    eph_early.kind = Some(EPHEMERAL_POST_TYPE.to_owned());
    let r1 = make_post(12, ch, Some(root.id), 200, "reply 1")?;
    let mut eph_late = make_post(13, ch, Some(root.id), 500, "late ephemeral")?;
    eph_late.kind = Some(EPHEMERAL_POST_TYPE.to_owned());

    let mut session = ThreadSession::new(ch, root.id, 1);
    let mut buf = PostBuffer::with_posts(vec![root.clone()]);

    assert_eq!(
        session.upsert_post(&mut buf, eph_early),
        ThreadUpsertOutcome::Inserted
    );
    assert_eq!(session.reply_count(&buf), 0);
    assert_eq!(session.oldest_reply_id, None);
    assert_eq!(session.latest_timestamp_ms(&buf), 100);
    assert_eq!(session.next_mark_read_timestamp(&buf), None);

    assert_eq!(
        session.upsert_post(&mut buf, r1.clone()),
        ThreadUpsertOutcome::Inserted
    );
    assert_eq!(
        session.upsert_post(&mut buf, eph_late),
        ThreadUpsertOutcome::Inserted
    );
    assert_eq!(session.reply_count(&buf), 1);
    assert_eq!(session.oldest_reply_id, Some(r1.id));
    assert_eq!(session.latest_timestamp_ms(&buf), 200);
    assert_eq!(session.next_mark_read_timestamp(&buf), Some(200));

    let mut channel_buf = PostBuffer::with_posts(vec![root]);
    assert!(session.sync_root_reply_count(&buf, &mut channel_buf));
    assert_eq!(channel_buf.posts[0].reply_count, 1);
    Ok(())
}

#[test]
fn apply_page_caps_buffer_across_many_pages_and_preserves_root() -> Result<(), serde_json::Error> {
    let ch = Uuid::from_u128(1);
    let root = make_post(1, ch, None, 100, "root")?;
    let mut session = ThreadSession::new(ch, root.id, 1);
    let mut buf = PostBuffer::with_posts(vec![root.clone()]);

    // Feed 25 pages of 50 replies (1250 replies total), newest page first then 24 older pages.
    let pages = 25_u128;
    let page_size = 50_u128;
    let total_replies = pages * page_size;
    for page_idx in 0..pages {
        let end = total_replies - page_idx * page_size;
        let start = end - page_size + 1;
        let mut page_posts = Vec::with_capacity(usize::try_from(page_size).unwrap_or(0) + 1);
        if page_idx == 0 {
            page_posts.push(root.clone());
        }
        for i in start..=end {
            page_posts.push(make_post(
                100 + i,
                ch,
                Some(root.id),
                1_000 + u64::try_from(i).unwrap_or(0),
                &format!("reply {i}"),
            )?);
        }
        let has_next = page_idx + 1 < pages;
        let _ = session.apply_page(&mut buf, post_list(page_posts, has_next), page_idx > 0);
        assert!(buf.posts.len() <= MAX_THREAD_POSTS_BUFFER);
        assert_eq!(buf.posts.first().map(|p| p.id), Some(root.id));
    }

    assert_eq!(buf.posts.len(), MAX_THREAD_POSTS_BUFFER);
    assert_eq!(session.root_post(&buf).map(|p| p.id), Some(root.id));
    assert_eq!(session.pagination, PaginationState::Exhausted);
    assert!(session.truncated);

    // Server reply count larger than the buffer cap must not be shrunk by sync_root_reply_count,
    // even after deleting a reply drops `buf.posts.len()` below `MAX_THREAD_POSTS_BUFFER`.
    let mut channel_root = root;
    channel_root.reply_count = 1_250;
    let mut channel_buf = PostBuffer::with_posts(vec![channel_root]);
    assert!(!session.sync_root_reply_count(&buf, &mut channel_buf));
    assert_eq!(channel_buf.posts[0].reply_count, 1_250);

    let doomed_reply_id = buf.posts[1].id;
    assert!(session.remove_reply(&mut buf, doomed_reply_id));
    assert_eq!(buf.posts.len(), MAX_THREAD_POSTS_BUFFER - 1);
    assert!(!session.sync_root_reply_count(&buf, &mut channel_buf));
    assert_eq!(channel_buf.posts[0].reply_count, 1_250);
    Ok(())
}

#[test]
fn upsert_post_caps_live_replies_and_preserves_root_and_newest() -> Result<(), serde_json::Error> {
    let ch = Uuid::from_u128(1);
    let root = make_post(1, ch, None, 100, "root")?;
    let mut session = ThreadSession::new(ch, root.id, 1);
    let mut buf = PostBuffer::with_posts(vec![root.clone()]);

    let total = u128::try_from(MAX_THREAD_POSTS_BUFFER + 50).unwrap_or(550);
    for i in 1..=total {
        let reply = make_post(
            1_000 + i,
            ch,
            Some(root.id),
            2_000 + u64::try_from(i).unwrap_or(0),
            &format!("live {i}"),
        )?;
        assert_eq!(
            session.upsert_post(&mut buf, reply),
            ThreadUpsertOutcome::Inserted
        );
    }

    assert_eq!(buf.posts.len(), MAX_THREAD_POSTS_BUFFER);
    assert!(session.truncated);
    assert_eq!(buf.posts.first().map(|p| p.id), Some(root.id));
    assert_eq!(
        buf.posts.last().map(|p| p.id),
        Some(Uuid::from_u128(1_000 + total))
    );
    Ok(())
}
