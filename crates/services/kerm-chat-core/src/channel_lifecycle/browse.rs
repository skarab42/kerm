//! Channel browsing filter modes, deduplication, fuzzy ranking, and privacy helpers.

use std::{cmp::Reverse, collections::HashSet, hash::BuildHasher};

use kerm_app::fuzzy::{FuzzyMatcher, FuzzyQuery};
use kerm_chat_api::{
    SearchChannelsRequest,
    models::channel::{Channel, ChannelType},
};
use uuid::Uuid;

/// Filter mode for browsing workspace channels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum BrowseChannelFilter {
    /// Active public and private channels.
    #[default]
    All,
    /// Active public channels only.
    Public,
    /// Active private channels only.
    Private,
    /// Archived (soft-deleted) channels only.
    Archived,
}

impl BrowseChannelFilter {
    /// Ordered list of all browse filter modes.
    pub const ALL: [Self; 4] = [Self::All, Self::Public, Self::Private, Self::Archived];

    const fn step(self, delta: usize) -> Self {
        let idx = match self {
            Self::All => 0,
            Self::Public => 1,
            Self::Private => 2,
            Self::Archived => 3,
        };
        Self::ALL[(idx + delta) % Self::ALL.len()]
    }

    /// Advances to the next filter mode, wrapping around.
    #[must_use]
    pub const fn next(self) -> Self {
        self.step(1)
    }

    /// Moves to the previous filter mode, wrapping around.
    #[must_use]
    pub const fn prev(self) -> Self {
        self.step(Self::ALL.len() - 1)
    }

    /// Builds a [`SearchChannelsRequest`] scoped to `team_id` matching this filter mode.
    #[must_use]
    pub fn to_search_request(
        self,
        team_id: Uuid,
        term: &str,
        page: u32,
        per_page: u32,
    ) -> SearchChannelsRequest {
        let (public, private, deleted) = match self {
            Self::All => (None, None, None),
            Self::Public => (Some(true), None, None),
            Self::Private => (None, Some(true), None),
            Self::Archived => (None, None, Some(true)),
        };
        SearchChannelsRequest {
            term: term.trim().to_owned(),
            team_ids: vec![team_id],
            public,
            private,
            deleted,
            page: Some(page),
            per_page: Some(per_page),
        }
    }

    const fn matches_channel(self, channel: &Channel) -> bool {
        if !is_lifecycle_manageable_channel(channel.kind) {
            return false;
        }
        match self {
            Self::All => !channel.is_archived(),
            Self::Public => !channel.is_archived() && matches!(channel.kind, ChannelType::Public),
            Self::Private => !channel.is_archived() && matches!(channel.kind, ChannelType::Private),
            Self::Archived => channel.is_archived(),
        }
    }
}

/// Single row produced by [`filter_browsed_channels`].
#[derive(Debug, Clone, Copy)]
pub struct BrowseChannelRow<'a> {
    /// Matched channel metadata.
    pub channel: &'a Channel,
    /// Whether the authenticated user is already a member of this channel.
    pub joined: bool,
}

/// Deduplicates, filters, and fuzzy-ranks browsed channels by `display_name`, `name`, and
/// `purpose`.
///
/// - Deduplicates by `channel.id` (preserving the first occurrence).
/// - Excludes direct and group DM channels (`Direct` / `Group`).
/// - Applies `filter` (`All` / `Public` / `Private` exclude archived channels; `Archived` keeps
///   only archived channels).
/// - When `hide_joined` is `true`, omits channels whose ID is in `joined_ids`.
/// - When `raw_query` is empty, returns matches sorted case-insensitively by `display_name`
///   (falling back to `name`). Otherwise ranks by fuzzy match score (preferring exact
///   case-insensitive matches on `display_name` or `name`).
#[must_use]
pub fn filter_browsed_channels<'a, S: BuildHasher>(
    channels: &'a [Channel],
    joined_ids: &HashSet<Uuid, S>,
    filter: BrowseChannelFilter,
    hide_joined: bool,
    raw_query: &str,
) -> Vec<BrowseChannelRow<'a>> {
    let needle = raw_query.trim().trim_start_matches('#');
    let query = FuzzyQuery::new_normalized(needle);
    let mut matcher = FuzzyMatcher::new();
    let mut seen = HashSet::with_capacity(channels.len());
    let mut ranked = Vec::new();

    for channel in channels {
        if !seen.insert(channel.id) || !filter.matches_channel(channel) {
            continue;
        }
        let joined = joined_ids.contains(&channel.id);
        if hide_joined && joined {
            continue;
        }

        let purpose = channel.purpose.as_deref().unwrap_or_default();
        let Some(score) =
            matcher.score_any(&[&channel.display_name, &channel.name, purpose], &query)
        else {
            continue;
        };
        let exact = !query.is_empty()
            && (channel.display_name.eq_ignore_ascii_case(needle)
                || channel.name.eq_ignore_ascii_case(needle));
        let sort_key = sort_label(channel);
        ranked.push((exact, score, sort_key, BrowseChannelRow { channel, joined }));
    }

    if query.is_empty() {
        ranked.sort_by(|a, b| {
            a.2.cmp(&b.2)
                .then_with(|| a.3.channel.id.cmp(&b.3.channel.id))
        });
    } else {
        ranked.sort_by(|a, b| {
            (Reverse(a.0), Reverse(a.1), &a.2, a.3.channel.id).cmp(&(
                Reverse(b.0),
                Reverse(b.1),
                &b.2,
                b.3.channel.id,
            ))
        });
    }

    ranked.into_iter().map(|(_, _, _, row)| row).collect()
}

/// Filters `channels` to unjoined, non-archived [`ChannelType::Public`] channels matching
/// `raw_query` via fuzzy ranking.
#[must_use]
pub fn filtered_unjoined_public_channels<'a, S: BuildHasher>(
    channels: &'a [Channel],
    joined_ids: &HashSet<Uuid, S>,
    raw_query: &str,
) -> Vec<&'a Channel> {
    filter_browsed_channels(
        channels,
        joined_ids,
        BrowseChannelFilter::Public,
        true,
        raw_query,
    )
    .into_iter()
    .map(|row| row.channel)
    .collect()
}

/// Returns `true` when `kind` supports channel lifecycle operations (rename, edit, archive,
/// restore, privacy conversion) — i.e., [`ChannelType::Public`] or [`ChannelType::Private`].
#[must_use]
pub const fn is_lifecycle_manageable_channel(kind: ChannelType) -> bool {
    matches!(kind, ChannelType::Public | ChannelType::Private)
}

/// Returns the opposite privacy [`ChannelType`] for public/private channels, or `None` for
/// direct / group DM channels.
#[must_use]
pub const fn toggled_channel_privacy(kind: ChannelType) -> Option<ChannelType> {
    match kind {
        ChannelType::Public => Some(ChannelType::Private),
        ChannelType::Private => Some(ChannelType::Public),
        ChannelType::Direct | ChannelType::Group => None,
    }
}

/// Returns `channel.display_name` when non-blank, falling back to `channel.name`.
#[must_use]
pub fn channel_display_name(channel: &Channel) -> &str {
    if channel.display_name.trim().is_empty() {
        channel.name.as_str()
    } else {
        channel.display_name.as_str()
    }
}

fn sort_label(channel: &Channel) -> String {
    channel_display_name(channel).to_lowercase()
}
