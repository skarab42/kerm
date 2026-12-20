//! Thread post sorting and page-merge helpers (`merge_older_posts`, `merge_refresh`).

use std::collections::HashSet;

use kerm_chat_api::models::post::Post;
use uuid::Uuid;

use crate::messages::PostBuffer;

/// Sorts thread posts root-first, then chronologically by `create_at`.
pub(super) fn sort_thread_posts(buffer: &mut PostBuffer, root_id: Uuid) {
    buffer
        .posts
        .sort_by_key(|post| (post.id != root_id, post.create_at));
}

/// Prepends older thread posts without duplicates and sorts root-first chronologically.
pub(super) fn merge_older_posts(buffer: &mut PostBuffer, root_id: Uuid, incoming: Vec<Post>) {
    for post in incoming {
        if !buffer.posts.iter().any(|p| p.id == post.id) {
            buffer.posts.push(post);
        }
    }
    sort_thread_posts(buffer, root_id);
}

/// Merges a refreshed newest thread page while preserving older paginated replies.
pub(super) fn merge_refresh(
    buffer: &mut PostBuffer,
    root_id: Uuid,
    incoming: Vec<Post>,
    has_next: bool,
) {
    if incoming.is_empty() {
        return;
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
    for post in incoming {
        if let Some(existing) = buffer.posts.iter_mut().find(|p| p.id == post.id) {
            *existing = post;
        } else {
            buffer.posts.push(post);
        }
    }
    sort_thread_posts(buffer, root_id);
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
