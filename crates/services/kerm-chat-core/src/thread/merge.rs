//! Thread post sorting, capping, and page-merge helpers (`merge_older_posts`, `merge_refresh`).

use std::collections::{HashMap, HashSet};

use kerm_chat_api::models::post::Post;
use uuid::Uuid;

use crate::messages::PostBuffer;

/// Sorts thread posts root-first, then chronologically by `create_at`.
pub(super) fn sort_thread_posts(buffer: &mut PostBuffer, root_id: Uuid) {
    buffer
        .posts
        .sort_by_key(|post| (post.id != root_id, post.create_at));
}

/// Trims oldest non-root replies when `buffer.posts` exceeds `max_buffer`, always preserving the
/// root post when present. Returns `true` if any post was evicted.
///
/// Assumes `buffer.posts` is already sorted root-first chronologically via [`sort_thread_posts`].
pub(super) fn cap_thread_buffer(buffer: &mut PostBuffer, root_id: Uuid, max_buffer: usize) -> bool {
    if buffer.posts.len() <= max_buffer {
        return false;
    }
    if max_buffer == 0 {
        buffer.posts.clear();
        return true;
    }
    let excess = buffer.posts.len() - max_buffer;
    if buffer.posts.first().is_some_and(|p| p.id == root_id) {
        buffer.posts.drain(1..=excess);
    } else {
        buffer.posts.drain(..excess);
    }
    true
}

/// Prepends older thread posts without duplicates, sorts root-first chronologically, and enforces
/// `max_buffer` while preserving the root post. Returns `true` if any post was evicted.
pub(super) fn merge_older_posts(
    buffer: &mut PostBuffer,
    root_id: Uuid,
    incoming: Vec<Post>,
    max_buffer: usize,
) -> bool {
    let mut seen_ids: HashSet<Uuid> = buffer.posts.iter().map(|p| p.id).collect();
    for post in incoming {
        if seen_ids.insert(post.id) {
            buffer.posts.push(post);
        }
    }
    sort_thread_posts(buffer, root_id);
    cap_thread_buffer(buffer, root_id, max_buffer)
}

/// Merges a refreshed newest thread page while preserving older paginated replies and enforcing
/// `max_buffer` with the root post preserved. Returns `true` if any post was evicted.
pub(super) fn merge_refresh(
    buffer: &mut PostBuffer,
    root_id: Uuid,
    incoming: Vec<Post>,
    has_next: bool,
    max_buffer: usize,
) -> bool {
    if incoming.is_empty() {
        return false;
    }
    let incoming_ids: HashSet<Uuid> = incoming.iter().map(|p| p.id).collect();
    let window_start = if has_next {
        incoming
            .iter()
            .filter(|p| p.id != root_id)
            .map(|p| p.create_at)
            .min()
            .unwrap_or(u64::MAX)
    } else {
        0
    };
    buffer.posts.retain(|post| {
        post.id == root_id
            || post.is_ephemeral()
            || post.create_at < window_start
            || incoming_ids.contains(&post.id)
    });
    let mut index_by_id: HashMap<Uuid, usize> = buffer
        .posts
        .iter()
        .enumerate()
        .map(|(idx, p)| (p.id, idx))
        .collect();
    for post in incoming {
        if let Some(&idx) = index_by_id.get(&post.id) {
            buffer.posts[idx] = post;
        } else {
            let idx = buffer.posts.len();
            index_by_id.insert(post.id, idx);
            buffer.posts.push(post);
        }
    }
    sort_thread_posts(buffer, root_id);
    cap_thread_buffer(buffer, root_id, max_buffer)
}

/// Iterates over non-ephemeral replies in `buffer` (excluding `root_id`).
pub(super) fn non_ephemeral_replies(
    buffer: &PostBuffer,
    root_id: Uuid,
) -> impl Iterator<Item = &Post> {
    buffer
        .posts
        .iter()
        .filter(move |p| p.id != root_id && !p.is_ephemeral())
}

/// Returns the highest `create_at` timestamp among non-ephemeral posts in `buffer`.
pub(super) fn latest_timestamp_ms(buffer: &PostBuffer) -> u64 {
    buffer
        .posts
        .iter()
        .filter(|p| !p.is_ephemeral())
        .map(|p| p.create_at)
        .max()
        .unwrap_or(0)
}

/// Synchronizes the root post's `reply_count` inside `channel_buffer` from `thread_buffer`.
pub(super) fn sync_root_reply_count(
    root_id: Uuid,
    is_exact: bool,
    thread_buffer: &PostBuffer,
    channel_buffer: &mut PostBuffer,
) -> bool {
    let loaded =
        u64::try_from(non_ephemeral_replies(thread_buffer, root_id).count()).unwrap_or(u64::MAX);
    let Some(root) = channel_buffer.posts.iter_mut().find(|p| p.id == root_id) else {
        return false;
    };
    let next = if is_exact {
        loaded
    } else {
        root.reply_count.max(loaded)
    };
    if root.reply_count == next {
        return false;
    }
    root.reply_count = next;
    true
}
