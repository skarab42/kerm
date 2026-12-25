//! Deterministic grouping and diacritic-insensitive filtering for channel members, linked
//! groups, and pending guest invitations.

use kerm_app::fuzzy::{FuzzyMatcher, FuzzyQuery};
use kerm_chat_api::models::channel::{ChannelGroup, ChannelType, PendingGuestInvite};

use super::ChannelMemberEntry;

/// View parameters controlling how channel members are grouped and filtered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelMembersView<'a> {
    /// Free-text filter query (diacritic- and case-insensitive).
    pub query: &'a str,
    /// Kind of channel being inspected.
    pub channel_kind: ChannelType,
    /// Whether the current viewer holds a guest role (hides pending guest invitations).
    pub viewer_is_guest: bool,
}

/// Filtered and deterministically sorted member sections for the Channel Members tab.
#[derive(Debug, Clone, Default)]
pub struct ChannelMembersGrouped<'a> {
    /// Channel administrators (always empty for DM/GM).
    pub admins: Vec<&'a ChannelMemberEntry>,
    /// User groups linked to the channel (always empty for DM/GM).
    pub groups: Vec<&'a ChannelGroup>,
    /// Non-admin members (or all members for DM/GM).
    pub members: Vec<&'a ChannelMemberEntry>,
    /// Pending external guest email invitations (always empty for DM/GM or guest viewers).
    pub pending_guests: Vec<&'a PendingGuestInvite>,
}

impl ChannelMembersGrouped<'_> {
    /// Returns the total number of visible rows across all four sections.
    #[must_use]
    pub const fn total_count(&self) -> usize {
        self.admins.len() + self.groups.len() + self.members.len() + self.pending_guests.len()
    }

    /// Returns `true` when every section is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.total_count() == 0
    }
}

/// Filters and groups `members`, `groups`, and `pending_guests` according to `view`.
///
/// - Uses [`FuzzyQuery::new_normalized`] for bidirectional diacritic- and case-insensitive
///   matching across usernames, nicknames, first/last names, group names, and guest emails.
/// - For [`ChannelType::Direct`] and [`ChannelType::Group`], places all matching members under
///   `members` and leaves `admins`, `groups`, and `pending_guests` empty.
/// - When `view.viewer_is_guest` is `true`, always hides `pending_guests`.
#[must_use]
pub fn group_channel_members<'a>(
    members: &'a [ChannelMemberEntry],
    groups: &'a [ChannelGroup],
    pending_guests: &'a [PendingGuestInvite],
    view: ChannelMembersView<'_>,
) -> ChannelMembersGrouped<'a> {
    let query = FuzzyQuery::new_normalized(view.query);
    let mut matcher = FuzzyMatcher::new();

    if matches!(view.channel_kind, ChannelType::Direct | ChannelType::Group) {
        let mut flat: Vec<&'a ChannelMemberEntry> = members
            .iter()
            .filter(|entry| matches_member(entry, &query, &mut matcher))
            .collect();
        sort_members(&mut flat);
        return ChannelMembersGrouped {
            members: flat,
            ..ChannelMembersGrouped::default()
        };
    }

    let mut admins = Vec::new();
    let mut regular = Vec::new();
    for entry in members {
        if !matches_member(entry, &query, &mut matcher) {
            continue;
        }
        if entry.is_admin() {
            admins.push(entry);
        } else {
            regular.push(entry);
        }
    }
    sort_members(&mut admins);
    sort_members(&mut regular);

    let mut filtered_groups: Vec<&'a ChannelGroup> = groups
        .iter()
        .filter(|group| matches_group(group, &query, &mut matcher))
        .collect();
    filtered_groups.sort_by(|a, b| group_sort_key(a).cmp(&group_sort_key(b)));

    let filtered_pending = if view.viewer_is_guest {
        Vec::new()
    } else {
        let mut invites: Vec<&'a PendingGuestInvite> = pending_guests
            .iter()
            .filter(|invite| matches_pending_guest(invite, &query, &mut matcher))
            .collect();
        invites.sort_by(|a, b| pending_guest_sort_key(a).cmp(&pending_guest_sort_key(b)));
        invites
    };

    ChannelMembersGrouped {
        admins,
        groups: filtered_groups,
        members: regular,
        pending_guests: filtered_pending,
    }
}

fn matches_member(
    entry: &ChannelMemberEntry,
    query: &FuzzyQuery,
    matcher: &mut FuzzyMatcher,
) -> bool {
    if query.is_empty() {
        return true;
    }
    let Some(user) = &entry.user else {
        let id_str = entry.user_id().to_string();
        return matcher.score(&id_str, query).is_some();
    };
    let full_name = join_name(user.first_name.as_deref(), user.last_name.as_deref());
    let fields = [
        user.username.as_str(),
        user.nickname.as_deref().unwrap_or(""),
        user.first_name.as_deref().unwrap_or(""),
        user.last_name.as_deref().unwrap_or(""),
        full_name.as_str(),
    ];
    matcher.score_any(&fields, query).is_some()
}

fn matches_group(group: &ChannelGroup, query: &FuzzyQuery, matcher: &mut FuzzyMatcher) -> bool {
    if query.is_empty() {
        return true;
    }
    matcher
        .score_any(&[group.display_name.as_str(), group.name.as_str()], query)
        .is_some()
}

fn matches_pending_guest(
    invite: &PendingGuestInvite,
    query: &FuzzyQuery,
    matcher: &mut FuzzyMatcher,
) -> bool {
    if query.is_empty() {
        return true;
    }
    let full_name = join_name(invite.first_name.as_deref(), invite.last_name.as_deref());
    let fields = [
        invite.email.as_str(),
        invite.first_name.as_deref().unwrap_or(""),
        invite.last_name.as_deref().unwrap_or(""),
        full_name.as_str(),
    ];
    matcher.score_any(&fields, query).is_some()
}

fn join_name(first: Option<&str>, last: Option<&str>) -> String {
    match (
        first.map(str::trim).filter(|s| !s.is_empty()),
        last.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        (Some(f), Some(l)) => format!("{f} {l}"),
        (Some(f), None) => f.to_owned(),
        (None, Some(l)) => l.to_owned(),
        (None, None) => String::new(),
    }
}

fn sort_members(entries: &mut [&ChannelMemberEntry]) {
    entries.sort_by_key(|a| member_sort_key(a));
}

fn member_sort_key(entry: &ChannelMemberEntry) -> (String, String, uuid::Uuid) {
    (
        entry.display_label().to_lowercase(),
        entry.username().unwrap_or_default().to_lowercase(),
        entry.user_id(),
    )
}

fn group_sort_key(group: &ChannelGroup) -> (String, String, &str) {
    let primary = if group.display_name.trim().is_empty() {
        group.name.as_str()
    } else {
        group.display_name.as_str()
    };
    (
        primary.to_lowercase(),
        group.name.to_lowercase(),
        group.id.as_str(),
    )
}

fn pending_guest_sort_key(invite: &PendingGuestInvite) -> (String, &str) {
    (invite.email.to_lowercase(), invite.id.as_str())
}
