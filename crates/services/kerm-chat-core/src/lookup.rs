//! Fuzzy lookup for channels, DMs, custom categories, workspaces, users, saved posts, and status args.

mod saved;
#[cfg(test)]
mod tests;
mod users;

use std::{cmp::Reverse, collections::HashMap, hash::BuildHasher};

use kerm_app::fuzzy::{FuzzyMatcher, FuzzyQuery};
use kerm_chat_api::models::{
    channel::{ChannelCategory, ChannelType},
    server::Server,
    user::{CustomStatus, User},
};
use uuid::Uuid;

pub use self::{
    saved::{
        SavedPostLookupContext, channel_display_label, channel_display_target,
        filtered_saved_posts, ordered_pinned_posts, ordered_posts_from_list, post_author_label,
    },
    users::{
        DmCandidate, SwitcherItem, dm_map_by_peer, dm_picker_candidates, existing_dm_for_user,
        filtered_switcher_items, find_exact_cached_user,
    },
};
use crate::{domain::ChannelEntry, model::dm_peer_id};

/// Finds the best matching channel in `entries` (`#` optional, smart-case fuzzy).
#[must_use]
pub fn find_channel_by_query(entries: &[ChannelEntry], raw_query: &str) -> Option<Uuid> {
    let needle = raw_query.trim().trim_start_matches('#');
    let mut lookup = LookupMatcher::new(needle);
    if lookup.is_empty() {
        return None;
    }
    entries
        .iter()
        .enumerate()
        .filter_map(|(idx, entry)| {
            let (exact, score) = lookup.score_any(&[&entry.label, &entry.channel.name])?;
            Some(((exact, score, Reverse(idx)), entry.channel.id))
        })
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, id)| id)
}

/// Finds the best matching existing DM channel for a user (`@` optional, smart-case fuzzy).
#[must_use]
pub fn find_dm_by_user<S: BuildHasher>(
    entries: &[ChannelEntry],
    users: &HashMap<Uuid, User, S>,
    me_id: Option<Uuid>,
    raw_query: &str,
) -> Option<Uuid> {
    let needle = raw_query.trim().trim_start_matches('@');
    let mut lookup = LookupMatcher::new(needle);
    if lookup.is_empty() {
        return None;
    }
    entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.channel.kind == ChannelType::Direct)
        .filter_map(|(idx, entry)| {
            let (exact, score) = dm_match_score(entry, users, me_id, &mut lookup)?;
            Some(((exact, score, Reverse(idx)), entry.channel.id))
        })
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, id)| id)
}

fn dm_match_score<S: BuildHasher>(
    entry: &ChannelEntry,
    users: &HashMap<Uuid, User, S>,
    me_id: Option<Uuid>,
    lookup: &mut LookupMatcher,
) -> Option<(bool, u32)> {
    let mut best = lookup.score_any(&[&entry.label]);
    if let Some(peer_id) = dm_peer_id(&entry.channel.name, me_id)
        && let Some(user) = users.get(&peer_id)
    {
        let user_score = lookup.score_any(&[
            &user.username,
            user.nickname.as_deref().unwrap_or(""),
            user.display_label(),
        ]);
        best = best.max(user_score);
    }
    best
}

/// Finds the best matching custom sidebar category by display name (smart-case fuzzy).
#[must_use]
pub fn find_custom_category_by_query<'a>(
    categories: &'a [ChannelCategory],
    raw_query: &str,
) -> Option<&'a ChannelCategory> {
    let mut lookup = LookupMatcher::new(raw_query.trim());
    if lookup.is_empty() {
        return None;
    }
    categories
        .iter()
        .enumerate()
        .filter(|(_, cat)| cat.kind == "custom")
        .filter_map(|(idx, cat)| {
            let (exact, score) = lookup.score_any(&[&cat.display_name])?;
            Some(((exact, score, Reverse(idx)), cat))
        })
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, cat)| cat)
}

/// Finds the best matching accessible workspace by subdomain or display name.
#[must_use]
pub fn find_server_by_query<'a>(servers: &'a [Server], raw_query: &str) -> Option<&'a Server> {
    let mut lookup = LookupMatcher::new(raw_query.trim());
    if lookup.is_empty() {
        return None;
    }
    servers
        .iter()
        .enumerate()
        .filter_map(|(idx, srv)| {
            let (exact, score) = lookup.score_any(&[srv.name.as_str(), &srv.display_name])?;
            Some(((exact, score, Reverse(idx)), srv))
        })
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, srv)| srv)
}

/// Returns all sidebar channel entries matching the Quick Switcher query.
#[must_use]
pub fn filtered_switcher_entries<'a>(
    entries: &'a [ChannelEntry],
    raw_query: &str,
) -> Vec<&'a ChannelEntry> {
    let needle = raw_query.trim().trim_start_matches(['#', '@']);
    let mut lookup = LookupMatcher::new(needle);
    if lookup.is_empty() {
        return entries.iter().collect();
    }
    let mut ranked: Vec<(bool, u32, usize, &ChannelEntry)> = entries
        .iter()
        .enumerate()
        .filter_map(|(idx, entry)| {
            let (exact, score) = lookup.score_any(&[&entry.label, &entry.channel.name])?;
            Some((exact, score, idx, entry))
        })
        .collect();
    ranked.sort_by_key(|&(exact, score, idx, _)| (Reverse(exact), Reverse(score), idx));
    ranked.into_iter().map(|(_, _, _, entry)| entry).collect()
}

/// Parses a `/status custom ...` or `/status :emoji: text` argument into a [`CustomStatus`].
#[must_use]
pub fn parse_custom_status_arg(raw: &str) -> Option<CustomStatus> {
    let body = if let Some(rest) = raw
        .strip_prefix("custom")
        .filter(|r| r.is_empty() || r.starts_with(char::is_whitespace))
    {
        rest.trim()
    } else if raw.starts_with(':') {
        raw
    } else {
        return None;
    };

    if body.is_empty() {
        return None;
    }

    if let Some(after_open) = body.strip_prefix(':')
        && let Some((code, rest)) = after_open.split_once(':')
        && !code.is_empty()
        && !code.contains(char::is_whitespace)
    {
        return Some(CustomStatus {
            emoji: code.to_owned(),
            text: rest.trim().to_owned(),
        });
    }

    Some(CustomStatus {
        emoji: "speech_balloon".to_owned(),
        text: body.to_owned(),
    })
}

struct LookupMatcher {
    matcher: FuzzyMatcher,
    query: FuzzyQuery,
    needle_lower: String,
}

impl LookupMatcher {
    fn new(needle: &str) -> Self {
        Self {
            matcher: FuzzyMatcher::new(),
            query: FuzzyQuery::new(needle),
            needle_lower: needle.to_lowercase(),
        }
    }

    const fn is_empty(&self) -> bool {
        self.query.is_empty()
    }

    fn score_any(&mut self, candidates: &[&str]) -> Option<(bool, u32)> {
        let score = self.matcher.score_any(candidates, &self.query)?;
        let exact = candidates
            .iter()
            .any(|c| !c.is_empty() && c.to_lowercase() == self.needle_lower);
        Some((exact, score))
    }
}
