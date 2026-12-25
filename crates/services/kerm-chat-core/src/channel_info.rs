//! Headless domain models, eligibility rules, grouping, and state mutations for the
//! Channel Info & Members panel (`Ctrl+Alt+I`).

mod grouping;
#[cfg(test)]
mod tests;

use std::collections::HashSet;

use kerm_chat_api::models::{
    channel::{ChannelGroup, ChannelMember, ChannelStats, ChannelType, PendingGuestInvite},
    user::User,
};
use uuid::Uuid;

pub use self::grouping::{ChannelMembersGrouped, ChannelMembersView, group_channel_members};
use crate::search::FileTypeFilter;

/// Number of channel members fetched per page (matches Mattermost/kChat default).
pub const CHANNEL_MEMBERS_PAGE_SIZE: u16 = 60;

/// Minimum member count at which the UI should highlight or surface the member search input.
pub const MEMBER_SEARCH_HINT_THRESHOLD: usize = 20;

/// Active tab inside the Channel Info & Members panel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ChannelInfoTab {
    /// Channel metadata (topic/header, purpose, stats, permalink, and quick actions).
    #[default]
    Info,
    /// Grouped member directory (admins, linked groups, members, and pending guests).
    Members,
    /// Files shared in the channel with [`FileTypeFilter`] chips.
    Files,
}

impl ChannelInfoTab {
    /// All panel tabs in cycling order.
    pub const ALL: &[Self] = &[Self::Info, Self::Members, Self::Files];

    /// Advances to the next tab in [`Self::ALL`], wrapping around.
    #[must_use]
    pub const fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }

    /// Moves to the previous tab in [`Self::ALL`], wrapping around.
    #[must_use]
    pub const fn prev(self) -> Self {
        Self::ALL[(self as usize + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// Hydrated channel member record combining [`ChannelMember`] with an optional [`User`] profile
/// and resolved guest flag.
#[derive(Debug, Clone)]
pub struct ChannelMemberEntry {
    /// Raw membership record (roles, scheme flags, unread/notify state).
    pub member: ChannelMember,
    /// Hydrated user profile, if available.
    pub user: Option<User>,
    /// `true` when the member is a guest (via `member.is_guest()` or `list_channel_guests`).
    pub is_guest: bool,
}

impl ChannelMemberEntry {
    /// Constructs a [`ChannelMemberEntry`], computing `is_guest` from both `member.is_guest()`
    /// and `is_listed_guest`.
    #[must_use]
    pub fn from_parts(member: ChannelMember, user: Option<User>, is_listed_guest: bool) -> Self {
        let is_guest = is_listed_guest || member.is_guest();
        Self {
            member,
            user,
            is_guest,
        }
    }

    /// Returns the member's user UUID.
    #[must_use]
    pub const fn user_id(&self) -> Uuid {
        self.member.user_id
    }

    /// Returns `true` when this member holds channel administrator privileges.
    #[must_use]
    pub fn is_admin(&self) -> bool {
        self.member.is_channel_admin()
    }

    /// Returns the member's username handle when a [`User`] profile is hydrated.
    #[must_use]
    pub fn username(&self) -> Option<&str> {
        self.user.as_ref().map(|u| u.username.as_str())
    }

    /// Returns a human-readable display label, falling back to the user UUID when no profile
    /// is hydrated or when both nickname and username are blank.
    #[must_use]
    pub fn display_label(&self) -> String {
        if let Some(user) = &self.user {
            let label = user.display_label().trim();
            if !label.is_empty() {
                return label.to_owned();
            }
        }
        self.member.user_id.to_string()
    }
}

/// Loaded snapshot of a channel's info, paginated members, linked groups, and pending guests.
#[derive(Debug, Clone)]
pub struct ChannelInfoSnapshot {
    /// Target channel UUID.
    pub channel_id: Uuid,
    /// Channel statistics (`member_count`, `guest_count`, `pinnedpost_count`, `files_count`).
    pub stats: ChannelStats,
    /// Loaded and hydrated channel members across fetched pages.
    pub members: Vec<ChannelMemberEntry>,
    /// Known guest user UUIDs for the channel (from `list_channel_guests` and member updates),
    /// retained across paginated `load_channel_members_page` requests.
    pub guest_ids: HashSet<Uuid>,
    /// Last zero-based member page index loaded.
    pub members_page: u32,
    /// Whether additional member pages may be available on the server.
    pub members_has_more: bool,
    /// User groups linked to the channel (empty for DM/GM or when unavailable).
    pub groups: Vec<ChannelGroup>,
    /// Pending guest email invitations (always empty for DM/GM or when the viewer is a guest).
    pub pending_guests: Vec<PendingGuestInvite>,
}

impl ChannelInfoSnapshot {
    /// Groups and filters this snapshot's members, linked groups, and pending guests according
    /// to `query`, `channel_kind`, and `viewer_is_guest`.
    #[must_use]
    pub fn grouped_members(
        &self,
        query: &str,
        channel_kind: ChannelType,
        viewer_is_guest: bool,
    ) -> ChannelMembersGrouped<'_> {
        group_channel_members(
            &self.members,
            &self.groups,
            &self.pending_guests,
            ChannelMembersView {
                query,
                channel_kind,
                viewer_is_guest,
            },
        )
    }

    /// Merges a newly fetched page of members into `self.members`, deduplicating by `user_id`
    /// and updating pagination state (`members_page`, `members_has_more`).
    pub fn merge_members_page(
        &mut self,
        incoming: Vec<ChannelMemberEntry>,
        page: u32,
        has_more: bool,
    ) {
        for entry in incoming {
            if let Some(existing) = self
                .members
                .iter_mut()
                .find(|m| m.user_id() == entry.user_id())
            {
                *existing = entry;
            } else {
                self.members.push(entry);
            }
        }
        self.members_page = page;
        self.members_has_more = has_more;
    }

    /// Inserts or updates a single member entry in `self.members`, keeping `stats.member_count`
    /// and `stats.guest_count` synchronized.
    ///
    /// Returns `true` if a new member was inserted, or `false` if an existing entry was updated.
    pub fn upsert_member(&mut self, entry: ChannelMemberEntry) -> bool {
        let uid = entry.user_id();
        if entry.is_guest {
            self.guest_ids.insert(uid);
        } else {
            self.guest_ids.remove(&uid);
        }
        if let Some(existing) = self.members.iter_mut().find(|m| m.user_id() == uid) {
            if existing.is_guest != entry.is_guest {
                if entry.is_guest {
                    self.stats.guest_count = self.stats.guest_count.saturating_add(1);
                } else {
                    self.stats.guest_count = self.stats.guest_count.saturating_sub(1);
                }
            }
            *existing = entry;
            return false;
        }
        if entry.is_guest {
            self.stats.guest_count = self.stats.guest_count.saturating_add(1);
        }
        self.stats.member_count = self.stats.member_count.saturating_add(1);
        self.members.push(entry);
        true
    }

    /// Removes the member with `user_id` from `self.members`, updating `stats.member_count`,
    /// `stats.guest_count`, and `guest_ids`.
    ///
    /// Returns `true` if a matching member was removed.
    pub fn remove_member(&mut self, user_id: Uuid) -> bool {
        let Some(idx) = self.members.iter().position(|m| m.user_id() == user_id) else {
            return false;
        };
        let removed = self.members.remove(idx);
        self.guest_ids.remove(&user_id);
        self.stats.member_count = self.stats.member_count.saturating_sub(1);
        if removed.is_guest {
            self.stats.guest_count = self.stats.guest_count.saturating_sub(1);
        }
        true
    }

    /// Updates the channel-admin state of `user_id` in `self.members`, keeping both
    /// `scheme_admin` and the `"channel_admin"` role token in `roles` consistent.
    ///
    /// Returns `true` if a matching member was found and updated.
    pub fn set_member_admin(&mut self, user_id: Uuid, is_admin: bool) -> bool {
        let Some(entry) = self.members.iter_mut().find(|m| m.user_id() == user_id) else {
            return false;
        };
        entry.member.scheme_admin = is_admin;
        let mut tokens: Vec<&str> = entry
            .member
            .roles
            .split_whitespace()
            .filter(|role| *role != "channel_admin")
            .collect();
        if is_admin {
            tokens.push("channel_admin");
        }
        entry.member.roles = tokens.join(" ");
        true
    }

    /// Removes the pending guest invitation with `invite_id` from `self.pending_guests`.
    ///
    /// Returns `true` if a matching invitation was removed.
    pub fn remove_pending_guest(&mut self, invite_id: &str) -> bool {
        let before = self.pending_guests.len();
        self.pending_guests.retain(|inv| inv.id != invite_id);
        self.pending_guests.len() != before
    }
}

/// Returns `true` when the viewer may manage channel members (add/remove/roles/invites).
///
/// Only non-guest viewers in [`ChannelType::Public`] or [`ChannelType::Private`] channels
/// are eligible.
#[must_use]
pub const fn can_manage_channel_members(channel_kind: ChannelType, viewer_is_guest: bool) -> bool {
    matches!(channel_kind, ChannelType::Public | ChannelType::Private) && !viewer_is_guest
}

/// Returns `true` when the viewer may promote or demote `target`'s channel admin role.
///
/// Always `false` for DM/GM channels, when the viewer is a guest, or when `target` is a guest.
#[must_use]
pub const fn can_toggle_member_admin(
    channel_kind: ChannelType,
    viewer_is_guest: bool,
    target: &ChannelMemberEntry,
) -> bool {
    can_manage_channel_members(channel_kind, viewer_is_guest) && !target.is_guest
}

/// Returns `true` when the viewer may remove `target` from the channel.
///
/// Always `false` for DM/GM channels, when the viewer is a guest, or when `target` is the
/// viewer themselves (leaving a channel uses `/leave`, not remove-member).
#[must_use]
pub fn can_remove_channel_member(
    channel_kind: ChannelType,
    viewer_is_guest: bool,
    viewer_id: Uuid,
    target: &ChannelMemberEntry,
) -> bool {
    can_manage_channel_members(channel_kind, viewer_is_guest) && target.user_id() != viewer_id
}

/// Returns `true` when the viewer may cancel pending guest email invitations for the channel.
#[must_use]
pub const fn can_cancel_pending_guest(channel_kind: ChannelType, viewer_is_guest: bool) -> bool {
    can_manage_channel_members(channel_kind, viewer_is_guest)
}

/// Builds the kChat file-search query string scoped to `channel_name` and optional `filter`.
///
/// Reuses [`FileTypeFilter::ext_query_clause`] to avoid duplicating extension lists. Returns
/// `None` if `channel_name` is empty or whitespace-only.
#[must_use]
pub fn build_channel_files_query(channel_name: &str, filter: FileTypeFilter) -> Option<String> {
    let trimmed = channel_name.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(filter.ext_query_clause().map_or_else(
        || format!("in:{trimmed}"),
        |ext_clause| format!("in:{trimmed} {ext_clause}"),
    ))
}
