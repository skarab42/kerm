//! Thread inbox, search, and flagged-post operations on [`DemoStore`].

use std::collections::BTreeMap;

use serde_json::{Value, json};
use uuid::Uuid;

use super::{DemoState, DemoStore, PostRecord, ThreadState};

/// Parameters for listing threads in the CRT inbox.
#[derive(Debug, Default)]
pub(crate) struct ThreadsFilter {
    pub(crate) unread_only: bool,
    pub(crate) before: Option<Uuid>,
    pub(crate) per_page: usize,
}

impl DemoStore {
    pub(crate) fn search_posts(&self, terms: &str, page: usize, per_page: usize) -> Value {
        let needle = terms.trim().to_ascii_lowercase();
        self.read(|state| {
            let mut matches: Vec<&PostRecord> = state
                .posts
                .values()
                .filter(|p| {
                    p.delete_at == 0 && p.message.to_ascii_lowercase().contains(needle.as_str())
                })
                .collect();
            matches.sort_by(|a, b| b.create_at.cmp(&a.create_at).then_with(|| b.id.cmp(&a.id)));
            paginate_posts(&matches, page, per_page)
        })
    }

    pub(crate) fn list_flagged_posts(&self, page: usize, per_page: usize) -> Value {
        self.read(|state| {
            let mut flagged: Vec<&PostRecord> = state
                .posts
                .values()
                .filter(|p| p.delete_at == 0 && state.flagged_posts.contains(&p.id))
                .collect();
            flagged.sort_by(|a, b| b.create_at.cmp(&a.create_at).then_with(|| b.id.cmp(&a.id)));
            paginate_posts(&flagged, page, per_page)
        })
    }

    pub(crate) fn set_flagged_posts(&self, post_ids: &[Uuid], flagged: bool) {
        self.write(|state| {
            for &id in post_ids {
                if flagged {
                    state.flagged_posts.insert(id);
                } else {
                    state.flagged_posts.remove(&id);
                }
            }
        });
    }

    pub(crate) fn list_threads(&self, filter: &ThreadsFilter) -> Value {
        self.read(|state| {
            let mut items = collect_followed_threads(state);
            items.sort_by_key(|a| std::cmp::Reverse(a.0));
            let total_unread_threads = items.iter().filter(|(_, _, u, _)| *u > 0).count() as u64;
            let total_unread_mentions: u64 = items.iter().map(|(_, _, _, m)| *m).sum();
            let filtered: Vec<_> = items
                .into_iter()
                .filter(|(_, _, unread, _)| !filter.unread_only || *unread > 0)
                .collect();
            let total = filtered.len() as u64;
            let start = filter
                .before
                .and_then(|id| filtered.iter().position(|(_, root, _, _)| root.id == id))
                .map_or(0, |idx| idx + 1);
            let limit = filter.per_page.clamp(1, 200);
            let threads: Vec<Value> = filtered
                .into_iter()
                .skip(start)
                .take(limit)
                .map(|(_, root, unread_replies, unread_mentions)| {
                    thread_summary_json(state, root, unread_replies, unread_mentions)
                })
                .collect();
            json!({
                "total": total,
                "total_unread_threads": total_unread_threads,
                "total_unread_mentions": total_unread_mentions,
                "threads": threads,
            })
        })
    }

    pub(crate) fn mark_thread_read(&self, thread_id: Uuid, timestamp_ms: u64) {
        self.write(|state| {
            let entry = state.threads.entry(thread_id).or_insert(ThreadState {
                following: true,
                last_viewed_at: timestamp_ms,
                unread_replies: 0,
                unread_mentions: 0,
            });
            entry.last_viewed_at = entry.last_viewed_at.max(timestamp_ms);
            entry.unread_replies = 0;
            entry.unread_mentions = 0;
        });
    }

    pub(crate) fn mark_all_threads_read(&self) {
        self.write(|state| {
            let ts = state.next_timestamp_ms();
            for entry in state.threads.values_mut() {
                entry.last_viewed_at = entry.last_viewed_at.max(ts);
                entry.unread_replies = 0;
                entry.unread_mentions = 0;
            }
        });
    }

    pub(crate) fn mark_thread_unread(&self, thread_id: Uuid) {
        self.write(|state| {
            let entry = state.threads.entry(thread_id).or_insert(ThreadState {
                following: true,
                last_viewed_at: 0,
                unread_replies: 1,
                unread_mentions: 0,
            });
            entry.unread_replies = entry.unread_replies.max(1);
        });
    }

    pub(crate) fn set_thread_following(&self, thread_id: Uuid, following: bool) {
        self.write(|state| {
            let ts = state.clock_ms;
            let entry = state.threads.entry(thread_id).or_insert(ThreadState {
                following,
                last_viewed_at: ts,
                unread_replies: 0,
                unread_mentions: 0,
            });
            entry.following = following;
        });
    }
}

fn paginate_posts(all: &[&PostRecord], page: usize, per_page: usize) -> Value {
    let limit = per_page.clamp(1, 200);
    let start = page.saturating_mul(limit);
    let slice = all.get(start..).map_or(&[][..], |tail| {
        let end = tail.len().min(limit);
        &tail[..end]
    });
    build_post_list_json(slice, all)
}

pub(super) fn build_post_list_json(slice: &[&PostRecord], all: &[&PostRecord]) -> Value {
    let order: Vec<Uuid> = slice.iter().map(|p| p.id).collect();
    let mut posts = BTreeMap::new();
    for post in slice {
        posts.insert(post.id, *post);
    }
    let has_next = slice
        .last()
        .is_some_and(|last| all.last().is_some_and(|tail| tail.id != last.id));
    let next_post_id = if has_next {
        slice.last().map_or_default(|p| p.id.to_string())
    } else {
        String::new()
    };
    let has_prev = slice
        .first()
        .is_some_and(|first| all.first().is_some_and(|head| head.id != first.id));
    let prev_post_id = if has_prev {
        slice.first().map_or_default(|p| p.id.to_string())
    } else {
        String::new()
    };
    json!({
        "order": order,
        "posts": posts,
        "next_post_id": next_post_id,
        "prev_post_id": prev_post_id,
        "has_next": has_next,
        "has_limitation": false,
    })
}

fn collect_followed_threads(state: &DemoState) -> Vec<(u64, &PostRecord, u64, u64)> {
    state
        .threads
        .iter()
        .filter(|(_, meta)| meta.following)
        .filter_map(|(root_id, meta)| {
            let root = state.posts.get(root_id).filter(|p| p.delete_at == 0)?;
            let sort_ts = root.last_reply_at.unwrap_or(root.create_at);
            Some((sort_ts, root, meta.unread_replies, meta.unread_mentions))
        })
        .collect()
}

fn thread_summary_json(
    state: &DemoState,
    root: &PostRecord,
    unread_replies: u64,
    unread_mentions: u64,
) -> Value {
    let last_viewed_at = state
        .threads
        .get(&root.id)
        .map_or(0, |meta| meta.last_viewed_at);
    json!({
        "id": root.id,
        "reply_count": root.reply_count,
        "last_reply_at": root.last_reply_at.unwrap_or(root.create_at),
        "last_viewed_at": last_viewed_at,
        "unread_replies": unread_replies,
        "unread_mentions": unread_mentions,
        "post": {
            "id": root.id,
            "channel_id": root.channel_id,
            "user_id": root.user_id,
            "message": root.message,
            "create_at": root.create_at,
            "props": root.props,
        },
    })
}
