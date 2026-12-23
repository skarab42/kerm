//! Saved-post fuzzy filtering, ordered post extraction, and channel/author label resolution.

use std::{cmp::Reverse, collections::HashMap, hash::BuildHasher};

use kerm_app::fuzzy::{FuzzyMatcher, FuzzyQuery};
use kerm_chat_api::models::{
    channel::Channel,
    post::{Post, PostList},
    user::{CurrentUser, User},
};
use uuid::Uuid;

use crate::{
    domain::{ChannelEntry, format_channel_target},
    messages::{is_deleted_post, resolve_author},
};

/// Workspace lookup context used to score saved posts across channel and author fields.
#[derive(Debug)]
pub struct SavedPostLookupContext<'a, S = std::collections::hash_map::RandomState> {
    /// Pre-resolved sidebar channel entries.
    pub channel_entries: &'a [ChannelEntry],
    /// Raw workspace channels.
    pub channels: &'a [Channel],
    /// Authenticated user profile, if loaded.
    pub me: Option<&'a CurrentUser>,
    /// Cached workspace user profiles.
    pub users: &'a HashMap<Uuid, User, S>,
}

/// Extracts ordered, non-deleted posts from a server [`PostList`] (preserving server order).
#[must_use]
pub fn ordered_posts_from_list(list: &PostList) -> Vec<Post> {
    list.order
        .iter()
        .filter_map(|id| list.posts.get(id))
        .filter(|post| !is_deleted_post(post))
        .cloned()
        .collect()
}

fn sort_pinned_posts_newest_first(posts: &mut [Post]) {
    posts.sort_by_key(|post| (Reverse(post.create_at), Reverse(post.id)));
}

/// Extracts non-deleted pinned posts from a server [`PostList`], sorted deterministically
/// newest-first by `(create_at, id)`.
#[must_use]
pub fn ordered_pinned_posts(list: &PostList) -> Vec<Post> {
    let mut posts = ordered_posts_from_list(list);
    sort_pinned_posts_newest_first(&mut posts);
    posts
}

/// Applies a post update to a channel's pinned-posts list when it targets `channel_id`.
///
/// Inserts or updates pinned, non-deleted, non-ephemeral posts and keeps `posts` sorted
/// deterministically newest-first by `(create_at, id)` (matching [`ordered_pinned_posts`]).
/// Deleted, unpinned, or ephemeral posts are removed if present.
///
/// Returns `true` when `posts` was modified.
pub fn apply_pinned_post_edit(posts: &mut Vec<Post>, channel_id: Uuid, post: &Post) -> bool {
    if post.channel_id != channel_id {
        return false;
    }
    if is_deleted_post(post) || !post.is_pinned || post.is_ephemeral() {
        let before = posts.len();
        posts.retain(|existing| existing.id != post.id);
        return posts.len() != before;
    }
    if let Some(slot) = posts.iter_mut().find(|existing| existing.id == post.id) {
        *slot = post.clone();
    } else {
        posts.push(post.clone());
    }
    sort_pinned_posts_newest_first(posts);
    true
}

/// Removes `post_id` from a channel's pinned-posts list when `event_channel_id` matches
/// `channel_id`.
///
/// Returns `true` when a matching post was removed.
pub fn remove_pinned_post(
    posts: &mut Vec<Post>,
    channel_id: Uuid,
    event_channel_id: Uuid,
    post_id: Uuid,
) -> bool {
    if event_channel_id != channel_id {
        return false;
    }
    let before = posts.len();
    posts.retain(|existing| existing.id != post_id);
    posts.len() != before
}

/// Filters `saved_posts` client-side via fuzzy search across message text, attachment summary,
/// channel label/slug, and resolved author name.
#[must_use]
pub fn filtered_saved_posts<'a, S: BuildHasher>(
    saved_posts: &'a [Post],
    raw_query: &str,
    ctx: &SavedPostLookupContext<'_, S>,
) -> Vec<&'a Post> {
    let query = FuzzyQuery::new(raw_query.trim());
    if query.is_empty() {
        return saved_posts.iter().collect();
    }
    let mut matcher = FuzzyMatcher::new();
    let mut ranked: Vec<(u32, usize, &'a Post)> = saved_posts
        .iter()
        .enumerate()
        .filter_map(|(idx, post)| {
            let score = score_saved_post(post, ctx, &mut matcher, &query)?;
            Some((score, idx, post))
        })
        .collect();
    ranked.sort_by_key(|&(score, idx, _)| (Reverse(score), idx));
    ranked.into_iter().map(|(_, _, post)| post).collect()
}

fn score_saved_post<S: BuildHasher>(
    post: &Post,
    ctx: &SavedPostLookupContext<'_, S>,
    matcher: &mut FuzzyMatcher,
    query: &FuzzyQuery,
) -> Option<u32> {
    let channel_label = channel_display_target(ctx.channel_entries, ctx.channels, post.channel_id);
    let channel_slug = ctx
        .channels
        .iter()
        .find(|c| c.id == post.channel_id)
        .map_or("", |c| c.name.as_str());
    let author = post_author_label(post, ctx.me, ctx.users);
    let attachment = post.attachment_summary().unwrap_or_default();
    matcher.score_any(
        &[
            &post.message,
            &attachment,
            &channel_label,
            channel_slug,
            &author,
        ],
        query,
    )
}

/// Resolves a plain display label (without `#`/`🔒`/`@` prefix) for `channel_id`, preferring
/// resolved sidebar entries so direct messages show the peer name instead of `<uuid>__<uuid>`.
#[must_use]
pub fn channel_display_label(
    entries: &[ChannelEntry],
    channels: &[Channel],
    channel_id: Uuid,
) -> Option<String> {
    if let Some(label) = entries
        .iter()
        .find(|e| e.channel.id == channel_id)
        .map(|e| e.label.trim())
        .filter(|s| !s.is_empty())
    {
        return Some(label.to_owned());
    }
    let ch = channels.iter().find(|c| c.id == channel_id)?;
    let raw = if ch.display_name.trim().is_empty() {
        ch.name.trim()
    } else {
        ch.display_name.trim()
    };
    (!raw.is_empty()).then(|| raw.to_owned())
}

/// Resolves a display target (`#channel`, `🔒 private`, `@dm`) for `channel_id`.
#[must_use]
pub fn channel_display_target(
    entries: &[ChannelEntry],
    channels: &[Channel],
    channel_id: Uuid,
) -> String {
    if let Some(entry) = entries.iter().find(|e| e.channel.id == channel_id) {
        return entry.display_target();
    }
    channels
        .iter()
        .find(|c| c.id == channel_id)
        .map_or_default(|c| {
            let label = if c.display_name.trim().is_empty() {
                c.name.as_str()
            } else {
                c.display_name.as_str()
            };
            format_channel_target(c.kind, label)
        })
}

/// Resolves the display-sanitized author label for `post` (integration/bot override, current user,
/// or user cache), matching [`resolve_author`].
#[must_use]
pub fn post_author_label<S: BuildHasher>(
    post: &Post,
    me: Option<&CurrentUser>,
    users: &HashMap<Uuid, User, S>,
) -> String {
    resolve_author(post, me, users).name.unwrap_or_default()
}
