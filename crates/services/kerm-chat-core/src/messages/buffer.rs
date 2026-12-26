//! Chronological post buffer, bidirectional pagination, edit merging, reactions, and read receipts.

mod interactions;
mod merge;

use std::{
    collections::{HashMap, HashSet},
    hash::BuildHasher,
};

use kerm_chat_api::models::post::{Post, PostList};
use uuid::Uuid;

pub use self::merge::{merge_edited_post, preserve_missing_metadata};
use crate::{
    domain::PaginationState,
    model::{MAX_CHANNEL_POSTS_BUFFER, POSTS_PAGE_SIZE},
};

/// Chronological, deduplicated post buffer shared by channel and thread streams.
#[derive(Debug, Default, Clone)]
pub struct PostBuffer {
    /// Chronologically sorted (`create_at` ascending) buffered posts.
    pub posts: Vec<Post>,
}

impl PostBuffer {
    /// Creates an empty [`PostBuffer`].
    #[must_use]
    pub const fn new() -> Self {
        Self { posts: Vec::new() }
    }

    /// Creates a [`PostBuffer`] seeded with `posts`.
    #[must_use]
    pub const fn with_posts(posts: Vec<Post>) -> Self {
        Self { posts }
    }

    /// Clears all buffered posts.
    pub fn clear(&mut self) {
        self.posts.clear();
    }

    /// Replaces the buffer with `fetched`, optionally preserving non-deleted local posts that
    /// were already present while a channel load was in flight.
    pub fn replace_from_page(&mut self, mut fetched: Vec<Post>, preserve_local: bool) {
        if preserve_local && !self.posts.is_empty() {
            let fetched_ids: HashSet<Uuid> = fetched.iter().map(|p| p.id).collect();
            for local in self.posts.drain(..) {
                if !fetched_ids.contains(&local.id) && !is_deleted_post(&local) {
                    fetched.push(local);
                }
            }
        }
        fetched.sort_by_key(|post| post.create_at);
        self.posts = fetched;
    }

    /// Merges a fetched `Latest` [`PostList`] page into the buffer, automatically determining
    /// whether the page covers the entire channel (`next_post_id.is_none()` and fewer than
    /// [`POSTS_PAGE_SIZE`] entries) so deletions inside the window are pruned accurately.
    pub fn merge_latest_page(&mut self, page: &PostList, max_buffer: usize) {
        let fetched = extract_channel_root_posts(page);
        let covers_entire_channel =
            page.next_post_id.is_none() && page.order.len() < usize::from(POSTS_PAGE_SIZE);
        self.merge_live_page(fetched, covers_entire_channel, max_buffer);
    }

    /// Merges a live-tail post page into the buffer, pruning posts deleted inside the fetched
    /// window and trimming oldest posts when exceeding `max_buffer`.
    pub fn merge_live_page(
        &mut self,
        incoming: Vec<Post>,
        covers_entire_channel: bool,
        max_buffer: usize,
    ) {
        if incoming.is_empty() {
            if covers_entire_channel {
                self.posts.retain(Post::is_ephemeral);
            }
            return;
        }

        let incoming_ids: HashSet<Uuid> = incoming.iter().map(|p| p.id).collect();
        let window_start = if covers_entire_channel {
            0
        } else {
            incoming.iter().map(|p| p.create_at).min().unwrap_or(0)
        };
        self.posts.retain(|post| {
            post.is_ephemeral() || post.create_at < window_start || incoming_ids.contains(&post.id)
        });

        for post in incoming {
            if let Some(existing) = self.posts.iter_mut().find(|p| p.id == post.id) {
                *existing = post;
            } else {
                self.posts.push(post);
            }
        }
        self.posts.sort_by_key(|post| post.create_at);
        if self.posts.len() > max_buffer {
            let excess = self.posts.len() - max_buffer;
            self.posts.drain(..excess);
        }
    }

    /// Prepends older root posts from `page`, deduplicating by ID and capping at `max_buffer`.
    ///
    /// When `self.posts.len() + older.len() > max_buffer`, retains the newest `remaining_slots`
    /// posts from `older` so the buffered history remains contiguous without gaps, and returns
    /// the exact number of newly retained posts.
    pub fn prepend_older_page(&mut self, page: &PostList, max_buffer: usize) -> usize {
        let remaining_slots = max_buffer.saturating_sub(self.posts.len());
        if remaining_slots == 0 {
            return 0;
        }
        let existing_ids: HashSet<Uuid> = self.posts.iter().map(|p| p.id).collect();
        let mut older: Vec<Post> = page
            .order
            .iter()
            .rev()
            .filter_map(|id| page.posts.get(id).cloned())
            .filter(|post| {
                !post.is_thread_reply()
                    && !is_deleted_post(post)
                    && !existing_ids.contains(&post.id)
            })
            .collect();
        if older.is_empty() {
            return 0;
        }
        older.sort_by_key(|post| post.create_at);
        if older.len() > remaining_slots {
            let excess = older.len() - remaining_slots;
            older.drain(..excess);
        }
        let new_post_count = older.len();
        self.posts.extend(older);
        self.posts.sort_by_key(|post| post.create_at);
        new_post_count
    }

    /// Merges newer paginated posts chronologically, deduplicating by ID and trimming oldest
    /// posts from the top when exceeding `max_buffer`. Returns the number of inserted posts.
    pub fn merge_newer_posts(&mut self, incoming: Vec<Post>, max_buffer: usize) -> usize {
        let existing: HashSet<Uuid> = self.posts.iter().map(|p| p.id).collect();
        let before = self.posts.len();
        self.posts
            .extend(incoming.into_iter().filter(|p| !existing.contains(&p.id)));
        let count = self.posts.len() - before;
        if count > 0 {
            self.posts.sort_by_key(|p| p.create_at);
            self.posts
                .drain(..self.posts.len().saturating_sub(max_buffer));
        }
        count
    }

    /// Updates an existing post in-place or appends `post` when `allow_insert` is `true`.
    /// Returns `true` when the buffer was modified.
    pub fn upsert(&mut self, post: Post, allow_insert: bool) -> bool {
        if let Some(existing) = self.posts.iter_mut().find(|p| p.id == post.id) {
            *existing = post;
            return true;
        }
        if !allow_insert {
            return false;
        }
        self.posts.push(post);
        self.posts.sort_by_key(|p| p.create_at);
        true
    }

    /// Updates an already-buffered post in-place using [`merge_edited_post`], preserving
    /// reply counts and metadata omitted by real-time edit payloads.
    pub fn apply_edit(&mut self, post: &Post) -> bool {
        let Some(existing) = self.posts.iter_mut().find(|p| p.id == post.id) else {
            return false;
        };
        merge_edited_post(existing, post.clone());
        true
    }

    /// Removes `post_id` if present, returning `true` when a post was removed.
    pub fn remove(&mut self, post_id: Uuid) -> bool {
        let before = self.posts.len();
        self.posts.retain(|p| p.id != post_id);
        self.posts.len() != before
    }

    /// Updates `post_id`'s pinned flag in place, returning `true` if the value changed.
    pub fn set_pinned(&mut self, post_id: Uuid, pinned: bool) -> bool {
        let Some(post) = self.posts.iter_mut().find(|p| p.id == post_id) else {
            return false;
        };
        if post.is_pinned == pinned {
            return false;
        }
        post.is_pinned = pinned;
        true
    }

    /// Returns the latest non-system, non-ephemeral, non-integration post in this buffer authored
    /// by `me_id`.
    #[must_use]
    pub fn latest_own_post(&self, me_id: Uuid) -> Option<&Post> {
        self.posts.iter().rev().find(|p| {
            !p.is_system() && !p.is_ephemeral() && !p.is_from_integration() && p.user_id == me_id
        })
    }

    /// Returns `Some((channel_id, latest_post_id))` when the latest non-ephemeral buffered post
    /// in `channel_id` has not yet been acknowledged in `last_viewed_post`, recording it
    /// optimistically.
    pub fn take_pending_read_receipt<S: BuildHasher>(
        &self,
        channel_id: Uuid,
        last_viewed_post: &mut HashMap<Uuid, Uuid, S>,
    ) -> Option<(Uuid, Uuid)> {
        let latest_id = self.posts.iter().rev().find(|p| !p.is_ephemeral())?.id;
        if last_viewed_post.get(&channel_id) == Some(&latest_id) {
            return None;
        }
        last_viewed_post.insert(channel_id, latest_id);
        Some((channel_id, latest_id))
    }
}

/// Rolls back an optimistic read-receipt entry when `view_channel` fails.
pub fn rollback_read_receipt<S: BuildHasher>(
    last_viewed_post: &mut HashMap<Uuid, Uuid, S>,
    channel_id: Uuid,
    post_id: Uuid,
) {
    if last_viewed_post.get(&channel_id) == Some(&post_id) {
        last_viewed_post.remove(&channel_id);
    }
}

/// Returns `true` if `post` has been soft-deleted (`delete_at > 0`).
#[must_use]
pub fn is_deleted_post(post: &Post) -> bool {
    post.delete_at.is_some_and(|ts| ts > 0)
}

/// Extracts chronologically ordered, non-deleted root posts from a server [`PostList`].
#[must_use]
pub fn extract_channel_root_posts(list: &PostList) -> Vec<Post> {
    list.order
        .iter()
        .rev()
        .filter_map(|id| list.posts.get(id).cloned())
        .filter(|post| !post.is_thread_reply() && !is_deleted_post(post))
        .collect()
}

/// Computes the next upward [`PaginationState`] after applying `page`.
#[must_use]
pub fn next_pagination_state(page: &PostList, buffered_len: usize) -> PaginationState {
    if page.order.is_empty() || buffered_len >= MAX_CHANNEL_POSTS_BUFFER {
        return PaginationState::Exhausted;
    }
    if page.next_post_id.is_some() || page.order.len() >= usize::from(POSTS_PAGE_SIZE) {
        PaginationState::HasMore
    } else {
        PaginationState::Exhausted
    }
}

/// Computes the next selected non-system post ID when moving by `delta`.
#[must_use]
pub fn next_selected_post_id(posts: &[Post], current: Option<Uuid>, delta: isize) -> Option<Uuid> {
    let ids: Vec<Uuid> = posts
        .iter()
        .filter(|post| !post.is_system())
        .map(|post| post.id)
        .collect();
    if ids.is_empty() {
        return None;
    }
    let next_idx = current
        .and_then(|id| ids.iter().position(|&p| p == id))
        .map_or_else(
            || ids.len() - 1,
            |idx| {
                let target = idx.cast_signed() + delta;
                usize::try_from(target.clamp(0, (ids.len() - 1).cast_signed())).unwrap_or(0)
            },
        );
    Some(ids[next_idx])
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use kerm_chat_api::models::post::{EPHEMERAL_POST_TYPE, Post, PostList, Reaction};
    use serde_json::json;
    use uuid::Uuid;

    use super::{PostBuffer, rollback_read_receipt};

    fn make_post(id: u128, create_at: u64, message: &str) -> Result<Post, serde_json::Error> {
        serde_json::from_value(json!({
            "id": Uuid::from_u128(id),
            "channel_id": Uuid::from_u128(100),
            "user_id": Uuid::from_u128(10),
            "message": message,
            "create_at": create_at,
        }))
    }

    #[test]
    fn edit_preserves_missing_metadata_and_reply_count() -> Result<(), serde_json::Error> {
        let mut original = make_post(1, 1_000, "old")?;
        original.reply_count = 3;
        original.last_reply_at = Some(2_000);
        let mut buffer = PostBuffer::with_posts(vec![original]);
        let react = Reaction {
            user_id: Uuid::from_u128(20),
            post_id: Uuid::from_u128(1),
            emoji_name: "rocket".to_owned(),
            create_at: Some(0),
        };
        assert!(buffer.apply_reaction_added(&react));

        let edited = make_post(1, 1_000, "updated")?;
        assert!(buffer.apply_edit(&edited));
        assert_eq!(buffer.posts[0].message, "updated");
        assert_eq!(buffer.posts[0].reply_count, 3);
        assert_eq!(buffer.posts[0].last_reply_at, Some(2_000));
        assert_eq!(
            buffer.posts[0].metadata.as_ref().map(|m| m.reactions.len()),
            Some(1)
        );
        Ok(())
    }

    #[test]
    fn read_receipt_deduplicates_and_rolls_back() -> Result<(), serde_json::Error> {
        let ch_id = Uuid::from_u128(100);
        let p1 = make_post(1, 1_000, "first")?;
        let p1_id = p1.id;
        let buffer = PostBuffer::with_posts(vec![p1]);
        let mut last_viewed = HashMap::new();

        assert_eq!(
            buffer.take_pending_read_receipt(ch_id, &mut last_viewed),
            Some((ch_id, p1_id))
        );
        assert_eq!(
            buffer.take_pending_read_receipt(ch_id, &mut last_viewed),
            None
        );
        rollback_read_receipt(&mut last_viewed, ch_id, p1_id);
        assert_eq!(
            buffer.take_pending_read_receipt(ch_id, &mut last_viewed),
            Some((ch_id, p1_id))
        );
        Ok(())
    }

    #[test]
    fn prepend_older_page_caps_contiguously_and_returns_retained_count()
    -> Result<(), serde_json::Error> {
        let max_buffer = 100;
        let existing_count = max_buffer - 10;
        let older_count = 50_u128;

        let existing: Vec<Post> = (older_count + 1..=older_count + existing_count as u128)
            .map(|i| make_post(i, u64::try_from(i).unwrap_or(0) * 1_000, &format!("p{i}")))
            .collect::<Result<_, _>>()?;
        let mut buffer = PostBuffer::with_posts(existing);

        let mut order = Vec::new();
        let mut posts = BTreeMap::new();
        for i in (1..=older_count).rev() {
            let post = make_post(i, u64::try_from(i).unwrap_or(0) * 1_000, &format!("p{i}"))?;
            order.push(post.id);
            posts.insert(post.id, post);
        }
        let page = PostList {
            order,
            posts,
            next_post_id: Some(Uuid::from_u128(999)),
            prev_post_id: None,
            has_next: true,
            has_limitation: false,
        };

        let inserted = buffer.prepend_older_page(&page, max_buffer);
        assert_eq!(inserted, 10);
        assert_eq!(buffer.posts.len(), max_buffer);
        assert_eq!(
            buffer.posts.first().map(|p| p.id),
            Some(Uuid::from_u128(older_count - 9))
        );
        for (idx, post) in buffer.posts.iter().enumerate() {
            let expected_id = (older_count - 9) + idx as u128;
            assert_eq!(post.id, Uuid::from_u128(expected_id));
        }
        Ok(())
    }

    #[test]
    fn merge_live_page_retains_ephemeral_posts_in_normal_and_empty_channel()
    -> Result<(), serde_json::Error> {
        let p1 = make_post(1, 1_000, "first")?;
        let mut eph = make_post(2, 1_500, "only visible to you")?;
        eph.kind = Some(EPHEMERAL_POST_TYPE.to_owned());
        let p2 = make_post(3, 2_000, "second")?;
        let p3 = make_post(4, 3_000, "third")?;

        let mut buffer = PostBuffer::with_posts(vec![p1.clone(), eph.clone(), p2]);
        buffer.merge_live_page(vec![p1, p3.clone()], true, 50);
        assert_eq!(
            buffer.posts.iter().map(|p| p.id).collect::<Vec<_>>(),
            vec![Uuid::from_u128(1), eph.id, p3.id]
        );

        buffer.merge_live_page(Vec::new(), true, 50);
        assert_eq!(
            buffer.posts.iter().map(|p| p.id).collect::<Vec<_>>(),
            vec![eph.id]
        );
        Ok(())
    }

    #[test]
    fn read_receipt_and_latest_own_post_ignore_ephemeral_posts() -> Result<(), serde_json::Error> {
        let ch_id = Uuid::from_u128(100);
        let me_id = Uuid::from_u128(10);
        let p1 = make_post(1, 1_000, "mine")?;
        let mut eph = make_post(2, 2_000, "ephemeral")?;
        eph.kind = Some(EPHEMERAL_POST_TYPE.to_owned());

        let buffer = PostBuffer::with_posts(vec![p1.clone(), eph.clone()]);
        assert_eq!(buffer.latest_own_post(me_id).map(|p| p.id), Some(p1.id));

        let mut last_viewed = HashMap::new();
        assert_eq!(
            buffer.take_pending_read_receipt(ch_id, &mut last_viewed),
            Some((ch_id, p1.id))
        );

        let only_ephemeral = PostBuffer::with_posts(vec![eph]);
        let mut empty_viewed = HashMap::new();
        assert_eq!(
            only_ephemeral.take_pending_read_receipt(ch_id, &mut empty_viewed),
            None
        );
        assert!(empty_viewed.is_empty());
        assert!(only_ephemeral.latest_own_post(me_id).is_none());
        Ok(())
    }

    #[test]
    fn set_pinned_updates_flag_and_reports_only_actual_changes() -> Result<(), serde_json::Error> {
        let p1 = make_post(1, 1_000, "hello")?;
        let p1_id = p1.id;
        let missing_id = Uuid::from_u128(999);
        let mut buffer = PostBuffer::with_posts(vec![p1]);

        assert!(!buffer.posts[0].is_pinned);
        // Unchanged (already false)
        assert!(!buffer.set_pinned(p1_id, false));
        assert!(!buffer.posts[0].is_pinned);
        // Changed false -> true
        assert!(buffer.set_pinned(p1_id, true));
        assert!(buffer.posts[0].is_pinned);
        // Unchanged (already true)
        assert!(!buffer.set_pinned(p1_id, true));
        assert!(buffer.posts[0].is_pinned);
        // Changed true -> false
        assert!(buffer.set_pinned(p1_id, false));
        assert!(!buffer.posts[0].is_pinned);
        // Missing post
        assert!(!buffer.set_pinned(missing_id, true));
        Ok(())
    }

    #[test]
    fn merge_latest_page_prunes_deletions_and_preserves_older_when_paginated()
    -> Result<(), serde_json::Error> {
        let p1 = make_post(1, 1_000, "oldest")?;
        let p2 = make_post(2, 2_000, "middle")?;
        let p3 = make_post(3, 3_000, "newest")?;

        // When next_post_id is None and len < POSTS_PAGE_SIZE, page covers entire channel:
        // p2 is missing from the page so it gets pruned, while p3 is inserted.
        let mut buffer = PostBuffer::with_posts(vec![p1.clone(), p2.clone()]);
        let full_page = PostList {
            order: vec![p3.id, p1.id],
            posts: BTreeMap::from([(p1.id, p1.clone()), (p3.id, p3.clone())]),
            next_post_id: None,
            prev_post_id: None,
            has_next: false,
            has_limitation: false,
        };
        buffer.merge_latest_page(&full_page, 100);
        let ids: Vec<Uuid> = buffer.posts.iter().map(|p| p.id).collect();
        assert_eq!(ids, vec![p1.id, p3.id]);

        // When next_post_id is Some, older posts before window_start are preserved.
        let mut paginated = PostBuffer::with_posts(vec![p1.clone(), p2.clone()]);
        let tail_page = PostList {
            order: vec![p3.id, p2.id],
            posts: BTreeMap::from([(p2.id, p2.clone()), (p3.id, p3.clone())]),
            next_post_id: Some(p1.id),
            prev_post_id: None,
            has_next: true,
            has_limitation: false,
        };
        paginated.merge_latest_page(&tail_page, 100);
        let ids: Vec<Uuid> = paginated.posts.iter().map(|p| p.id).collect();
        assert_eq!(ids, vec![p1.id, p2.id, p3.id]);
        Ok(())
    }

    #[test]
    fn acknowledgement_mutations_and_edit_merge_preserve_priority_and_acks()
    -> Result<(), serde_json::Error> {
        use kerm_chat_api::models::post::{
            PostAcknowledgement, PostMetadata, PostPriority, PostPriorityLevel,
        };

        let mut original = make_post(1, 1_000, "urgent task")?;
        original.metadata = Some(PostMetadata {
            priority: Some(PostPriority {
                priority: PostPriorityLevel::Urgent,
                requested_ack: true,
                persistent_notifications: true,
            }),
            ..PostMetadata::default()
        });
        let mut buffer = PostBuffer::with_posts(vec![original]);

        let post_id = Uuid::from_u128(1);
        let u1 = Uuid::from_u128(20);
        let u2 = Uuid::from_u128(21);
        let ack1 = PostAcknowledgement {
            user_id: u1,
            post_id,
            acknowledged_at: 5_000,
        };

        assert!(buffer.apply_acknowledgement_added(&ack1));
        assert!(!buffer.apply_acknowledgement_added(&ack1));
        let updated_ack1 = PostAcknowledgement {
            acknowledged_at: 6_000,
            ..ack1
        };
        assert!(buffer.apply_acknowledgement_added(&updated_ack1));
        assert_eq!(buffer.posts[0].acknowledgements().len(), 1);
        assert_eq!(buffer.posts[0].acknowledgements()[0].acknowledged_at, 6_000);

        // Partial edit payload omitting priority and acknowledgements preserves both.
        let edited = make_post(1, 1_000, "urgent task (edited)")?;
        assert!(buffer.apply_edit(&edited));
        assert_eq!(buffer.posts[0].message, "urgent task (edited)");
        assert_eq!(buffer.posts[0].priority_level(), PostPriorityLevel::Urgent);
        assert!(buffer.posts[0].requests_acknowledgement());
        assert_eq!(buffer.posts[0].acknowledgements().len(), 1);

        // Removing missing user returns false; removing existing user returns true.
        assert!(!buffer.apply_acknowledgement_removed(post_id, u2));
        assert!(buffer.apply_acknowledgement_removed(post_id, u1));
        assert_eq!(buffer.posts[0].acknowledgements(), []);
        assert!(!buffer.apply_acknowledgement_removed(Uuid::from_u128(999), u1));
        Ok(())
    }
}
