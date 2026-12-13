//! State and candidate ranking for the `/msg` DM user picker and `Ctrl+K` New DM entries.

use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
};

use kerm_chat_api::models::{
    channel::{Channel, ChannelType},
    user::User,
};
use kerm_tui::{FuzzyMatcher, FuzzyQuery};
use uuid::Uuid;

use super::{AppState, ChannelEntry, Overlay, dm_peer_id};

/// Interactive state for the `/msg` user search & DM creation modal.
#[derive(Debug, Clone)]
pub(crate) struct DmPickerState {
    pub(crate) query: String,
    pub(crate) selected: usize,
    pub(crate) loading: bool,
    pub(crate) request_id: u64,
    pub(crate) results: Vec<User>,
    pub(crate) pending_message: Option<String>,
}

impl PartialEq for DmPickerState {
    fn eq(&self, other: &Self) -> bool {
        self.query == other.query
            && self.selected == other.selected
            && self.loading == other.loading
            && self.request_id == other.request_id
            && self.pending_message == other.pending_message
            && self.results.len() == other.results.len()
            && self
                .results
                .iter()
                .zip(&other.results)
                .all(|(a, b)| a.id == b.id && a.username == b.username)
    }
}

impl Eq for DmPickerState {}

/// Resolved candidate row inside the `/msg` DM picker.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DmCandidate<'a> {
    pub(crate) user: &'a User,
    pub(crate) existing_dm_id: Option<Uuid>,
}

/// Entry displayed in the `Ctrl+K` Quick Switcher (existing channel/DM or new DM user).
#[derive(Debug, Clone, Copy)]
pub(crate) enum SwitcherItem<'a> {
    Channel(&'a ChannelEntry),
    NewDm(&'a User),
}

impl AppState {
    /// Allocates a new monotonic request ID for `/msg` user listing and search requests.
    pub(crate) const fn next_dm_search_request_id(&mut self) -> u64 {
        self.dm_search_request_id = self.dm_search_request_id.wrapping_add(1);
        self.dm_search_request_id
    }

    /// Returns `true` when the `/msg` DM picker is open and waiting for a server response.
    #[must_use]
    pub(crate) fn is_dm_picker_loading(&self) -> bool {
        matches!(&self.overlay, Overlay::DmPicker(picker) if picker.loading)
    }

    /// Ensures `channel` exists in `self.channels` and rebuilds the sidebar immediately so
    /// newly created DMs can be opened with zero blank delay while `RefreshChannels` syncs.
    pub(crate) fn ensure_channel_entry(&mut self, channel: Channel) {
        if !self
            .channels
            .iter()
            .any(|existing| existing.id == channel.id)
        {
            self.channels.push(channel);
        }
        self.rebuild_sidebar();
    }

    /// Returns the existing 1-on-1 DM channel UUID with `user_id`, if present in the sidebar.
    #[must_use]
    pub(crate) fn existing_dm_for_user(&self, user_id: Uuid) -> Option<Uuid> {
        let me_id = self.me.as_ref().map(|m| m.id);
        self.channel_entries
            .iter()
            .find(|entry| {
                entry.channel.kind == ChannelType::Direct
                    && dm_peer_id(&entry.channel.name, me_id) == Some(user_id)
            })
            .map(|entry| entry.channel.id)
    }

    /// Finds an active cached user whose username matches `needle` case-insensitively,
    /// excluding the authenticated user and deleted accounts.
    #[must_use]
    pub(crate) fn find_exact_cached_user(&self, needle: &str) -> Option<Uuid> {
        let trimmed = needle.trim().trim_start_matches('@');
        if trimmed.is_empty() {
            return None;
        }
        let me_id = self.me.as_ref().map(|m| m.id);
        self.users
            .values()
            .find(|user| {
                Some(user.id) != me_id
                    && user.delete_at == 0
                    && user.username.eq_ignore_ascii_case(trimmed)
            })
            .map(|user| user.id)
    }

    /// Returns deduplicated, locally filtered, deterministically ranked DM picker candidates
    /// merging `picker.results` and cached `self.users`.
    #[must_use]
    pub(crate) fn dm_picker_candidates<'a>(
        &'a self,
        picker: &'a DmPickerState,
    ) -> Vec<DmCandidate<'a>> {
        let me_id = self.me.as_ref().map(|m| m.id);
        let dm_by_peer = self.dm_map_by_peer(me_id);
        let merged = merge_active_users(&picker.results, &self.users, me_id);
        rank_user_candidates(merged, &picker.query, &dm_by_peer)
    }

    /// Returns Quick Switcher items: all matching channels/DMs first, followed by matching
    /// cached workspace users who do not yet have an open DM in the sidebar.
    #[must_use]
    pub(crate) fn filtered_switcher_items(&self, raw_query: &str) -> Vec<SwitcherItem<'_>> {
        let mut items: Vec<SwitcherItem<'_>> = self
            .filtered_switcher_entries(raw_query)
            .into_iter()
            .map(SwitcherItem::Channel)
            .collect();
        let me_id = self.me.as_ref().map(|m| m.id);
        let existing_peers: HashSet<Uuid> = self.dm_map_by_peer(me_id).into_keys().collect();
        let empty_dm_map = HashMap::new();
        let eligible: Vec<&User> = self
            .users
            .values()
            .filter(|user| {
                Some(user.id) != me_id && user.delete_at == 0 && !existing_peers.contains(&user.id)
            })
            .collect();
        let ranked = rank_user_candidates(eligible, raw_query, &empty_dm_map);
        items.extend(ranked.into_iter().map(|c| SwitcherItem::NewDm(c.user)));
        items
    }

    fn dm_map_by_peer(&self, me_id: Option<Uuid>) -> HashMap<Uuid, Uuid> {
        self.channel_entries
            .iter()
            .filter(|entry| entry.channel.kind == ChannelType::Direct)
            .filter_map(|entry| {
                let peer_id = dm_peer_id(&entry.channel.name, me_id)?;
                Some((peer_id, entry.channel.id))
            })
            .collect()
    }
}

fn merge_active_users<'a>(
    remote: &'a [User],
    cached: &'a HashMap<Uuid, User>,
    me_id: Option<Uuid>,
) -> Vec<&'a User> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for user in remote.iter().chain(cached.values()) {
        if Some(user.id) == me_id || user.delete_at > 0 {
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

    ranked.sort_by_key(|r| {
        (
            Reverse(r.exact),
            Reverse(r.has_dm),
            Reverse(r.score),
            r.username_lower.clone(),
            r.id,
        )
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
