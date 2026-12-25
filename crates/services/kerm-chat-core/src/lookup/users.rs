//! User candidate ranking for the `/msg` DM picker and `Ctrl+K` Quick Switcher New DM entries.

use std::{
    collections::{HashMap, HashSet},
    hash::BuildHasher,
};

use kerm_app::fuzzy::{FuzzyMatcher, FuzzyQuery};
use kerm_chat_api::models::{
    channel::{Channel, ChannelType},
    user::User,
};
use uuid::Uuid;

use super::filtered_switcher_entries;
use crate::{
    channel_lifecycle::filtered_unjoined_public_channels, domain::ChannelEntry, model::dm_peer_id,
};

/// Resolved candidate row inside the `/msg` DM picker.
#[derive(Debug, Clone, Copy)]
pub struct DmCandidate<'a> {
    /// Matched workspace user.
    pub user: &'a User,
    /// Existing 1-on-1 DM channel ID with `user`, if already open in the sidebar.
    pub existing_dm_id: Option<Uuid>,
}

/// Entry displayed in the `Ctrl+K` Quick Switcher (existing channel/DM, unjoined public channel,
/// or new DM user).
#[derive(Debug, Clone, Copy)]
pub enum SwitcherItem<'a> {
    /// Existing sidebar channel or DM.
    Channel(&'a ChannelEntry),
    /// Non-archived public channel in the workspace that the user has not joined yet.
    UnjoinedChannel(&'a Channel),
    /// Cached workspace user without an existing sidebar DM.
    NewDm(&'a User),
}

/// Returns the existing 1-on-1 DM channel UUID with `user_id`, if present in `entries`.
#[must_use]
pub fn existing_dm_for_user(
    entries: &[ChannelEntry],
    me_id: Option<Uuid>,
    user_id: Uuid,
) -> Option<Uuid> {
    entries
        .iter()
        .find(|entry| {
            entry.channel.kind == ChannelType::Direct
                && dm_peer_id(&entry.channel.name, me_id) == Some(user_id)
        })
        .map(|entry| entry.channel.id)
}

/// Returns the existing 1-on-1 DM channel UUID with `user_id`, if present in `channels`
/// (including hidden DMs excluded from sidebar entries).
#[must_use]
pub fn existing_dm_in_channels(
    channels: &[Channel],
    me_id: Option<Uuid>,
    user_id: Uuid,
) -> Option<Uuid> {
    channels
        .iter()
        .find(|ch| ch.kind == ChannelType::Direct && dm_peer_id(&ch.name, me_id) == Some(user_id))
        .map(|ch| ch.id)
}

/// Builds a map of `peer_user_id -> dm_channel_id` from direct-message sidebar entries.
#[must_use]
pub fn dm_map_by_peer(entries: &[ChannelEntry], me_id: Option<Uuid>) -> HashMap<Uuid, Uuid> {
    entries
        .iter()
        .filter(|entry| entry.channel.kind == ChannelType::Direct)
        .filter_map(|entry| {
            let peer_id = dm_peer_id(&entry.channel.name, me_id)?;
            Some((peer_id, entry.channel.id))
        })
        .collect()
}

/// Finds an active cached user whose username matches `needle` case-insensitively,
/// excluding deleted accounts (the authenticated user is eligible for Self-DM).
#[must_use]
pub fn find_exact_cached_user<S: BuildHasher>(
    users: &HashMap<Uuid, User, S>,
    needle: &str,
) -> Option<Uuid> {
    let trimmed = needle.trim().trim_start_matches('@');
    if trimmed.is_empty() {
        return None;
    }
    users
        .values()
        .find(|user| user.delete_at == 0 && user.username.eq_ignore_ascii_case(trimmed))
        .map(|user| user.id)
}

/// Returns deduplicated, locally filtered, deterministically ranked DM picker candidates
/// merging `remote` search results and `cached` users.
#[must_use]
pub fn dm_picker_candidates<'a, S: BuildHasher>(
    remote: &'a [User],
    cached: &'a HashMap<Uuid, User, S>,
    entries: &[ChannelEntry],
    me_id: Option<Uuid>,
    raw_query: &str,
) -> Vec<DmCandidate<'a>> {
    let dm_by_peer = dm_map_by_peer(entries, me_id);
    let merged = merge_active_users(remote, cached);
    rank_user_candidates(merged, raw_query, &dm_by_peer)
}

/// Returns Quick Switcher items in deterministic priority order:
/// 1. Matching joined channels and DMs ([`SwitcherItem::Channel`]),
/// 2. Matching unjoined non-archived public channels ([`SwitcherItem::UnjoinedChannel`]),
/// 3. Matching cached workspace users without an existing DM ([`SwitcherItem::NewDm`]).
#[must_use]
pub fn filtered_switcher_items<'a, S: BuildHasher>(
    entries: &'a [ChannelEntry],
    unjoined_channels: &'a [Channel],
    users: &'a HashMap<Uuid, User, S>,
    me_id: Option<Uuid>,
    raw_query: &str,
) -> Vec<SwitcherItem<'a>> {
    let mut items: Vec<SwitcherItem<'a>> = filtered_switcher_entries(entries, raw_query)
        .into_iter()
        .map(SwitcherItem::Channel)
        .collect();
    let joined_ids: HashSet<Uuid> = entries.iter().map(|entry| entry.channel.id).collect();
    items.extend(
        filtered_unjoined_public_channels(unjoined_channels, &joined_ids, raw_query)
            .into_iter()
            .map(SwitcherItem::UnjoinedChannel),
    );
    let existing_peers: HashSet<Uuid> = dm_map_by_peer(entries, me_id).into_keys().collect();
    let empty_dm_map = HashMap::new();
    let eligible: Vec<&User> = users
        .values()
        .filter(|user| user.delete_at == 0 && !existing_peers.contains(&user.id))
        .collect();
    let ranked = rank_user_candidates(eligible, raw_query, &empty_dm_map);
    items.extend(ranked.into_iter().map(|c| SwitcherItem::NewDm(c.user)));
    items
}

fn merge_active_users<'a, S: BuildHasher>(
    remote: &'a [User],
    cached: &'a HashMap<Uuid, User, S>,
) -> Vec<&'a User> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for user in remote.iter().chain(cached.values()) {
        if user.delete_at > 0 {
            continue;
        }
        if seen.insert(user.id) {
            out.push(user);
        }
    }
    out
}

struct RankedCandidate<'a> {
    exact: bool,
    has_dm: bool,
    score: u32,
    username_lower: String,
    id: Uuid,
    candidate: DmCandidate<'a>,
}

fn rank_user_candidates<'a>(
    users: Vec<&'a User>,
    raw_query: &str,
    dm_by_peer: &HashMap<Uuid, Uuid>,
) -> Vec<DmCandidate<'a>> {
    let needle = raw_query.trim().trim_start_matches('@');
    let query = FuzzyQuery::new(needle);
    let mut matcher = FuzzyMatcher::new();

    let mut ranked: Vec<RankedCandidate<'a>> = users
        .into_iter()
        .filter_map(|user| {
            let (exact, score) = score_user(user, needle, &query, &mut matcher)?;
            let existing_dm_id = dm_by_peer.get(&user.id).copied();
            Some(RankedCandidate {
                exact,
                has_dm: existing_dm_id.is_some(),
                score,
                username_lower: user.username.to_lowercase(),
                id: user.id,
                candidate: DmCandidate {
                    user,
                    existing_dm_id,
                },
            })
        })
        .collect();

    ranked.sort_by(|a, b| {
        b.exact
            .cmp(&a.exact)
            .then_with(|| b.has_dm.cmp(&a.has_dm))
            .then_with(|| b.score.cmp(&a.score))
            .then_with(|| a.username_lower.cmp(&b.username_lower))
            .then_with(|| a.id.cmp(&b.id))
    });
    ranked.into_iter().map(|r| r.candidate).collect()
}

fn score_user(
    user: &User,
    needle: &str,
    query: &FuzzyQuery,
    matcher: &mut FuzzyMatcher,
) -> Option<(bool, u32)> {
    if query.is_empty() {
        return Some((false, 0));
    }
    let fields = [
        user.username.as_str(),
        user.nickname.as_deref().unwrap_or(""),
        user.first_name.as_deref().unwrap_or(""),
        user.last_name.as_deref().unwrap_or(""),
        user.display_label(),
    ];
    let score = matcher.score_any(&fields, query)?;
    let exact = user.username.eq_ignore_ascii_case(needle);
    Some((exact, score))
}
