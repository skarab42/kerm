//! Fuzzy lookup for channels, DMs, custom categories, workspaces, users, saved posts, and status args.

mod gm;
mod saved;
#[cfg(test)]
mod tests;
mod users;

use std::{cmp::Reverse, collections::HashMap, hash::BuildHasher};

use kerm_app::fuzzy::{FuzzyMatcher, FuzzyQuery};
use kerm_chat_api::models::{
    channel::{ChannelCategory, ChannelType},
    server::Server,
    user::{CustomStatus, PresenceState, User},
};
use uuid::Uuid;

pub use self::{
    gm::{
        DmPickerItem, DmPickerLookupContext, ToggleGmPeerOutcome, build_gm_participant_ids,
        dm_picker_items, toggle_gm_peer,
    },
    saved::{
        SavedPostLookupContext, apply_pinned_post_edit, channel_display_label,
        channel_display_target, filtered_saved_posts, ordered_pinned_posts,
        ordered_posts_from_list, post_author_label, remove_pinned_post,
    },
    users::{
        DmCandidate, SwitcherItem, dm_map_by_peer, dm_picker_candidates, existing_dm_for_user,
        existing_dm_in_channels, filtered_switcher_items, find_exact_cached_user,
    },
};
use crate::{domain::ChannelEntry, model::dm_peer_id};

/// Finds the best matching channel in `entries` (`#` optional, smart-case fuzzy).
#[must_use]
pub fn find_channel_by_query(entries: &[ChannelEntry], raw_query: &str) -> Option<Uuid> {
    find_channel_matching(entries, raw_query, |_| true)
}

/// Resolves a channel or DM query with explicit `#` / `@` prefix routing:
/// - Leading `#`: searches non-DM channels exclusively (never matches or falls back to a DM).
/// - Leading `@`: searches DMs exclusively via [`find_dm_by_user`] (never matches a channel).
/// - Unprefixed: searches channels via [`find_channel_by_query`], falling back to [`find_dm_by_user`].
#[must_use]
pub fn find_channel_or_dm<S: BuildHasher>(
    entries: &[ChannelEntry],
    users: &HashMap<Uuid, User, S>,
    me_id: Option<Uuid>,
    raw_query: &str,
) -> Option<Uuid> {
    let trimmed = raw_query.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('#') {
        return find_channel_matching(entries, trimmed, |entry| {
            entry.channel.kind != ChannelType::Direct
        });
    }
    if trimmed.starts_with('@') {
        return find_dm_by_user(entries, users, me_id, trimmed);
    }
    find_channel_by_query(entries, trimmed)
        .or_else(|| find_dm_by_user(entries, users, me_id, trimmed))
}

fn find_channel_matching(
    entries: &[ChannelEntry],
    raw_query: &str,
    predicate: impl Fn(&ChannelEntry) -> bool,
) -> Option<Uuid> {
    let needle = raw_query.trim().trim_start_matches('#');
    let mut lookup = LookupMatcher::new(needle);
    if lookup.is_empty() {
        return None;
    }
    entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| predicate(entry))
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

/// Returns all accessible workspaces matching `raw_query` by subdomain or display name.
///
/// An empty query returns all `servers` in their original order; non-empty queries rank
/// exact matches first, then higher fuzzy scores, preserving original order on ties.
#[must_use]
pub fn filtered_servers<'a>(servers: &'a [Server], raw_query: &str) -> Vec<&'a Server> {
    let mut lookup = LookupMatcher::new(raw_query.trim());
    if lookup.is_empty() {
        return servers.iter().collect();
    }
    let mut ranked: Vec<(bool, u32, usize, &Server)> = servers
        .iter()
        .enumerate()
        .filter_map(|(idx, srv)| {
            let (exact, score) = lookup.score_any(&[srv.name.as_str(), &srv.display_name])?;
            Some((exact, score, idx, srv))
        })
        .collect();
    ranked.sort_by_key(|&(exact, score, idx, _)| (Reverse(exact), Reverse(score), idx));
    ranked.into_iter().map(|(_, _, _, srv)| srv).collect()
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

/// Maximum character length allowed for custom status text by kChat.
pub const CUSTOM_STATUS_MAX_CHARS: usize = 100;

/// Parsed `/status [arg]` command intent shared across chat frontends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusCommandArg<'a> {
    /// Empty or whitespace-only argument: open the interactive status picker.
    OpenPicker,
    /// Standard presence state (`online`, `away`, `dnd`, `offline`).
    Presence(PresenceState),
    /// Clear the active custom status (`clear` or `unset`).
    ClearCustom,
    /// Bare `custom` keyword without emoji/text: display custom-status usage.
    CustomUsage,
    /// Set a custom status with emoji shortcode and text clamped to [`CUSTOM_STATUS_MAX_CHARS`].
    SetCustom(CustomStatus),
    /// Unrecognized status argument (trimmed).
    Unknown(&'a str),
}

/// Parses a `/status [arg]` argument into a typed [`StatusCommandArg`], clamping custom status
/// text to [`CUSTOM_STATUS_MAX_CHARS`] characters.
#[must_use]
pub fn parse_status_command_arg(raw: &str) -> StatusCommandArg<'_> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return StatusCommandArg::OpenPicker;
    }
    if trimmed.eq_ignore_ascii_case("clear") || trimmed.eq_ignore_ascii_case("unset") {
        return StatusCommandArg::ClearCustom;
    }
    if let Some(status) = PresenceState::parse_standard(trimmed) {
        return StatusCommandArg::Presence(status);
    }
    if let Some(rest) = strip_custom_keyword(trimmed) {
        let body = rest.trim();
        return if body.is_empty() {
            StatusCommandArg::CustomUsage
        } else {
            StatusCommandArg::SetCustom(parse_custom_status_body(body))
        };
    }
    if trimmed.starts_with(':') {
        return StatusCommandArg::SetCustom(parse_custom_status_body(trimmed));
    }
    StatusCommandArg::Unknown(trimmed)
}

fn strip_custom_keyword(input: &str) -> Option<&str> {
    let prefix = input.get(..6)?;
    let rest = input.get(6..)?;
    if prefix.eq_ignore_ascii_case("custom")
        && (rest.is_empty() || rest.starts_with(char::is_whitespace))
    {
        Some(rest)
    } else {
        None
    }
}

fn parse_custom_status_body(body: &str) -> CustomStatus {
    if let Some(after_open) = body.strip_prefix(':')
        && let Some((code, rest)) = after_open.split_once(':')
        && !code.is_empty()
        && !code.contains(char::is_whitespace)
    {
        return CustomStatus {
            emoji: code.to_owned(),
            text: clamp_custom_status_text(rest.trim()),
        };
    }
    CustomStatus {
        emoji: "speech_balloon".to_owned(),
        text: clamp_custom_status_text(body),
    }
}

fn clamp_custom_status_text(text: &str) -> String {
    text.chars().take(CUSTOM_STATUS_MAX_CHARS).collect()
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
