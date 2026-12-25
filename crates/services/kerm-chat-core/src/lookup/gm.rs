//! Group Message multi-select peer helpers and `/msg` DM/GM item ranking.

use std::{collections::HashSet, hash::BuildHasher};

use kerm_app::fuzzy::{FuzzyMatcher, FuzzyQuery};
use kerm_chat_api::models::{
    channel::{Channel, ChannelType},
    user::User,
};
use uuid::Uuid;

use super::users::{DmCandidate, dm_picker_candidates};
use crate::{domain::ChannelEntry, model::MAX_GM_PEERS};

/// Entry displayed in the `/msg` Direct / Group Message picker.
#[derive(Debug, Clone, Copy)]
pub enum DmPickerItem<'a> {
    /// Active workspace user selectable for a 1-on-1 DM or multi-user GM.
    User(DmCandidate<'a>),
    /// Existing active Group Message channel.
    GroupMessage(&'a Channel),
}

/// Outcome of toggling a user in the `/msg` multi-select Group Message peer list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToggleGmPeerOutcome {
    /// Peer was added to the selection.
    Added,
    /// Peer was already selected and has been removed.
    Removed,
    /// Selection already holds [`MAX_GM_PEERS`] peers.
    LimitReached,
    /// The authenticated user cannot be added as a GM peer (Self-DM is 1-on-1 only).
    SelfNotAllowed,
}

/// Workspace lookup sources used to rank `/msg` users and existing Group Messages.
#[derive(Debug)]
pub struct DmPickerLookupContext<'a, S = std::collections::hash_map::RandomState> {
    /// Remote user search results for the active picker query.
    pub remote_users: &'a [User],
    /// Cached workspace user profiles.
    pub cached_users: &'a std::collections::HashMap<Uuid, User, S>,
    /// Pre-resolved sidebar channel entries (used to detect existing 1-on-1 DMs).
    pub entries: &'a [ChannelEntry],
    /// Remote group message search results for the active picker query.
    pub remote_groups: &'a [Channel],
    /// Local workspace channels (including hidden group messages).
    pub local_channels: &'a [Channel],
    /// Authenticated user ID, if loaded.
    pub me_id: Option<Uuid>,
}

/// Toggles `user_id` inside `selected` according to Mattermost/kChat GM peer limits.
pub fn toggle_gm_peer(
    selected: &mut Vec<Uuid>,
    user_id: Uuid,
    me_id: Option<Uuid>,
) -> ToggleGmPeerOutcome {
    if let Some(pos) = selected.iter().position(|&id| id == user_id) {
        selected.remove(pos);
        return ToggleGmPeerOutcome::Removed;
    }
    if me_id == Some(user_id) {
        return ToggleGmPeerOutcome::SelfNotAllowed;
    }
    if selected.len() >= MAX_GM_PEERS {
        return ToggleGmPeerOutcome::LimitReached;
    }
    selected.push(user_id);
    ToggleGmPeerOutcome::Added
}

/// Builds the ordered, deduplicated participant list `[me_id, ...]` for `POST /api/v4/channels/group`.
#[must_use]
pub fn build_gm_participant_ids(me_id: Uuid, selected_peers: &[Uuid]) -> Vec<Uuid> {
    let mut seen = HashSet::with_capacity(selected_peers.len() + 1);
    let mut ids = Vec::with_capacity(selected_peers.len() + 1);
    seen.insert(me_id);
    ids.push(me_id);
    for &peer_id in selected_peers {
        if seen.insert(peer_id) {
            ids.push(peer_id);
        }
    }
    ids
}

/// Returns `/msg` picker rows combining ranked workspace users and (when `include_groups` is
/// `true`) matching active Group Message channels.
#[must_use]
pub fn dm_picker_items<'a, S: BuildHasher>(
    ctx: &DmPickerLookupContext<'a, S>,
    raw_query: &str,
    include_groups: bool,
) -> Vec<DmPickerItem<'a>> {
    let mut items: Vec<DmPickerItem<'a>> = dm_picker_candidates(
        ctx.remote_users,
        ctx.cached_users,
        ctx.entries,
        ctx.me_id,
        raw_query,
    )
    .into_iter()
    .map(DmPickerItem::User)
    .collect();
    if include_groups {
        items.extend(
            rank_group_channels(ctx.remote_groups, ctx.local_channels, raw_query)
                .into_iter()
                .map(DmPickerItem::GroupMessage),
        );
    }
    items
}

struct RankedGroup<'a> {
    exact: bool,
    score: u32,
    last_post_at: u64,
    display_lower: String,
    channel: &'a Channel,
}

fn rank_group_channels<'a>(
    remote_groups: &'a [Channel],
    local_channels: &'a [Channel],
    raw_query: &str,
) -> Vec<&'a Channel> {
    let needle = raw_query.trim().trim_start_matches('@');
    let query = FuzzyQuery::new(needle);
    let mut matcher = FuzzyMatcher::new();
    let mut seen = HashSet::new();

    let mut ranked: Vec<RankedGroup<'a>> = remote_groups
        .iter()
        .chain(local_channels.iter())
        .filter(|ch| ch.kind == ChannelType::Group && ch.delete_at == 0 && seen.insert(ch.id))
        .filter_map(|ch| {
            let (exact, score) = if query.is_empty() {
                (false, 0)
            } else {
                let fields = [ch.display_name.as_str(), ch.name.as_str()];
                let score = matcher.score_any(&fields, &query)?;
                let exact = ch.display_name.eq_ignore_ascii_case(needle)
                    || ch.name.eq_ignore_ascii_case(needle);
                (exact, score)
            };
            Some(RankedGroup {
                exact,
                score,
                last_post_at: ch.last_post_at,
                display_lower: ch.display_name.to_lowercase(),
                channel: ch,
            })
        })
        .collect();

    ranked.sort_by_key(|entry| {
        (
            std::cmp::Reverse(entry.exact),
            std::cmp::Reverse(entry.score),
            std::cmp::Reverse(entry.last_post_at),
            entry.display_lower.clone(),
            entry.channel.id,
        )
    });
    ranked.into_iter().map(|entry| entry.channel).collect()
}
