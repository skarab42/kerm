//! `/mute` and `/unmute` target resolution and sidebar mute helpers.

use std::{
    collections::{HashMap, HashSet},
    hash::BuildHasher,
};

use kerm_chat_api::models::{
    channel::{ChannelCategory, ChannelMember},
    user::User,
};
use uuid::Uuid;

use super::CUSTOM_SECTION_PREFIX;
use crate::{
    domain::{ChannelEntry, SidebarMuteTarget, SidebarRow},
    lookup::{find_channel_by_query, find_custom_category_by_query, find_dm_by_user},
};

/// Resolved target of a `/mute <query>` or `/unmute <query>` command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedMuteTarget {
    /// Mute or unmute a specific channel or DM.
    Channel(Uuid),
    /// Mute or unmute a custom sidebar category by ID.
    Category(String),
}

/// Workspace slices needed by [`resolve_mute_target`].
#[derive(Debug)]
pub struct MuteLookup<'a, S = std::collections::hash_map::RandomState> {
    /// Pre-resolved sidebar channel entries.
    pub channel_entries: &'a [ChannelEntry],
    /// Workspace sidebar categories.
    pub categories: &'a [ChannelCategory],
    /// Cached workspace users for DM resolution.
    pub users: &'a HashMap<Uuid, User, S>,
    /// Authenticated user ID, if loaded.
    pub me_id: Option<Uuid>,
}

/// Resolves a `/mute` or `/unmute` target query using canonical precedence:
/// `#` → channel, `@` → DM, exact custom category (unless an exact channel matches),
/// fuzzy channel/DM, then fuzzy custom category.
#[must_use]
pub fn resolve_mute_target<S: BuildHasher>(
    query: &str,
    lookup: &MuteLookup<'_, S>,
) -> Option<ResolvedMuteTarget> {
    let trimmed = query.trim();
    if trimmed.starts_with('#') {
        return find_channel_by_query(lookup.channel_entries, trimmed)
            .map(ResolvedMuteTarget::Channel);
    }
    if trimmed.starts_with('@') {
        return find_dm_by_user(lookup.channel_entries, lookup.users, lookup.me_id, trimmed)
            .map(ResolvedMuteTarget::Channel);
    }

    let lower = trimmed.to_lowercase();
    let exact_cat_id = lookup
        .categories
        .iter()
        .find(|cat| cat.kind == "custom" && cat.display_name.to_lowercase() == lower)
        .map(|cat| cat.id.clone());
    let has_exact_channel = lookup.channel_entries.iter().any(|entry| {
        entry.label.to_lowercase() == lower || entry.channel.name.to_lowercase() == lower
    });
    if let Some(cat_id) = exact_cat_id
        && !has_exact_channel
    {
        return Some(ResolvedMuteTarget::Category(cat_id));
    }

    if let Some(channel_id) = find_channel_by_query(lookup.channel_entries, trimmed)
        .or_else(|| find_dm_by_user(lookup.channel_entries, lookup.users, lookup.me_id, trimmed))
    {
        return Some(ResolvedMuteTarget::Channel(channel_id));
    }
    find_custom_category_by_query(lookup.categories, trimmed)
        .map(|cat| ResolvedMuteTarget::Category(cat.id.clone()))
}

/// Returns the mutable channel or custom category represented by a highlighted sidebar row.
#[must_use]
pub fn selected_sidebar_mute_target(
    row: Option<&SidebarRow>,
    categories: &[ChannelCategory],
) -> Option<SidebarMuteTarget> {
    match row? {
        SidebarRow::Channel(e) => Some(SidebarMuteTarget::Channel {
            id: e.channel.id,
            muted: e.muted,
        }),
        SidebarRow::Header(h) => {
            let id = h.id.strip_prefix(CUSTOM_SECTION_PREFIX)?;
            let cat = categories
                .iter()
                .find(|c| c.kind == "custom" && c.id == id)?;
            Some(SidebarMuteTarget::Category {
                id: cat.id.clone(),
                muted: cat.muted,
            })
        }
        SidebarRow::DraftsView | SidebarRow::ThreadsView | SidebarRow::ShowMore { .. } => None,
    }
}

/// Returns the set of channel IDs belonging to any muted sidebar category.
#[must_use]
pub fn muted_category_channel_ids(categories: &[ChannelCategory]) -> HashSet<Uuid> {
    categories
        .iter()
        .filter(|cat| cat.muted)
        .flat_map(|cat| cat.channel_ids.iter().copied())
        .collect()
}

/// Returns the set of channel IDs belonging to a muted custom sidebar category.
///
/// Channels in a muted custom category remain inside their custom category section (with
/// `muted = true` and a muted category header) instead of being moved into `SECTION_MUTED`.
#[must_use]
pub fn muted_custom_category_channel_ids(categories: &[ChannelCategory]) -> HashSet<Uuid> {
    categories
        .iter()
        .filter(|cat| cat.kind == "custom" && cat.muted)
        .flat_map(|cat| cat.channel_ids.iter().copied())
        .collect()
}

/// Returns `true` when `channel_id` is muted directly or via a muted sidebar category.
#[must_use]
pub fn is_channel_muted<S1: BuildHasher, S2: BuildHasher>(
    channel_id: Uuid,
    members: &HashMap<Uuid, ChannelMember, S1>,
    muted_cat_ids: &HashSet<Uuid, S2>,
) -> bool {
    muted_cat_ids.contains(&channel_id)
        || members
            .get(&channel_id)
            .is_some_and(ChannelMember::is_muted)
}

/// When unmuting `channel_id` is blocked because the channel itself is not muted but belongs
/// to a muted category, returns that blocking [`ChannelCategory`].
#[must_use]
pub fn blocking_muted_category<'a, S: BuildHasher>(
    channel_id: Uuid,
    members: &HashMap<Uuid, ChannelMember, S>,
    categories: &'a [ChannelCategory],
) -> Option<&'a ChannelCategory> {
    if members
        .get(&channel_id)
        .is_some_and(ChannelMember::is_muted)
    {
        return None;
    }
    categories
        .iter()
        .find(|cat| cat.muted && cat.channel_ids.contains(&channel_id))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use kerm_chat_api::models::{
        channel::{CategorySorting, Channel, ChannelCategory, ChannelUnreadSummary},
        user::User,
    };
    use uuid::Uuid;

    use super::{MuteLookup, ResolvedMuteTarget, resolve_mute_target};
    use crate::domain::ChannelEntry;

    fn sample_entry(
        id: u128,
        kind: &str,
        name: &str,
        label: &str,
    ) -> Result<ChannelEntry, serde_json::Error> {
        let ch: Channel = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(id),
            "team_id": Uuid::from_u128(100),
            "type": kind,
            "name": name,
            "display_name": label,
        }))?;
        Ok(ChannelEntry {
            channel: ch,
            unread: ChannelUnreadSummary::default(),
            label: label.to_owned(),
            peer_status: None,
            muted: false,
        })
    }

    fn custom_category(id: &str, name: &str) -> ChannelCategory {
        ChannelCategory {
            id: id.to_owned(),
            user_id: None,
            team_id: None,
            kind: "custom".to_owned(),
            display_name: name.to_owned(),
            collapsed: false,
            muted: false,
            sorting: CategorySorting::Default,
            channel_ids: Vec::new(),
        }
    }

    #[test]
    fn resolve_mute_target_respects_prefix_and_exact_category_precedence()
    -> Result<(), serde_json::Error> {
        let me_id = Uuid::from_u128(10);
        let alice_id = Uuid::from_u128(20);
        let ch_id = Uuid::from_u128(1);
        let dm_id = Uuid::from_u128(2);
        let entries = vec![
            sample_entry(1, "O", "ops-alerts", "Ops Alerts")?,
            sample_entry(2, "D", &format!("{me_id}__{alice_id}"), "Alice")?,
        ];
        let categories = vec![
            custom_category("cat-ops", "Ops"),
            custom_category("cat-design", "Design"),
        ];
        let alice: User = serde_json::from_value(serde_json::json!({
            "id": alice_id,
            "username": "alice",
        }))?;
        let mut users = HashMap::new();
        users.insert(alice_id, alice);

        let lookup = MuteLookup {
            channel_entries: &entries,
            categories: &categories,
            users: &users,
            me_id: Some(me_id),
        };

        assert_eq!(
            resolve_mute_target("#ops", &lookup),
            Some(ResolvedMuteTarget::Channel(ch_id))
        );
        assert_eq!(
            resolve_mute_target("@alice", &lookup),
            Some(ResolvedMuteTarget::Channel(dm_id))
        );
        assert_eq!(
            resolve_mute_target("Ops", &lookup),
            Some(ResolvedMuteTarget::Category("cat-ops".to_owned()))
        );
        assert_eq!(
            resolve_mute_target("ops-alerts", &lookup),
            Some(ResolvedMuteTarget::Channel(ch_id))
        );
        assert_eq!(
            resolve_mute_target("des", &lookup),
            Some(ResolvedMuteTarget::Category("cat-design".to_owned()))
        );
        assert_eq!(resolve_mute_target("unknown", &lookup), None);
        Ok(())
    }
}
