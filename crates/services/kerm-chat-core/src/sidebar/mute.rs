//! `/mute` and `/unmute` target resolution and sidebar mute helpers.

use std::{collections::HashMap, hash::BuildHasher};

use kerm_chat_api::models::channel::{ChannelCategory, ChannelMember};
use uuid::Uuid;

use super::CUSTOM_SECTION_PREFIX;
use crate::domain::{ChannelEntry, SidebarMuteTarget, SidebarRow};

/// Resolved target of a `/mute <query>` or `/unmute <query>` command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedMuteTarget {
    /// Mute or unmute a specific channel or DM.
    Channel(Uuid),
    /// Mute or unmute a custom sidebar category by ID.
    Category(String),
}

/// Lookup callbacks and workspace slices needed by [`resolve_mute_target`].
#[expect(
    missing_debug_implementations,
    reason = "holds borrowed lookup closure references"
)]
pub struct MuteLookup<'a> {
    /// Pre-resolved sidebar channel entries.
    pub channel_entries: &'a [ChannelEntry],
    /// Workspace sidebar categories.
    pub categories: &'a [ChannelCategory],
    /// Fuzzy channel matcher (`#` optional).
    pub find_channel: &'a dyn Fn(&str) -> Option<Uuid>,
    /// Fuzzy DM matcher (`@` optional).
    pub find_dm: &'a dyn Fn(&str) -> Option<Uuid>,
    /// Fuzzy custom category matcher returning the category ID.
    pub find_category: &'a dyn Fn(&str) -> Option<String>,
}

/// Resolves a `/mute` or `/unmute` target query using canonical precedence:
/// `#` → channel, `@` → DM, exact custom category (unless an exact channel matches),
/// fuzzy channel/DM, then fuzzy custom category.
#[must_use]
pub fn resolve_mute_target(query: &str, lookup: &MuteLookup<'_>) -> Option<ResolvedMuteTarget> {
    let trimmed = query.trim();
    if trimmed.starts_with('#') {
        return (lookup.find_channel)(trimmed).map(ResolvedMuteTarget::Channel);
    }
    if trimmed.starts_with('@') {
        return (lookup.find_dm)(trimmed).map(ResolvedMuteTarget::Channel);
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

    if let Some(channel_id) = (lookup.find_channel)(trimmed).or_else(|| (lookup.find_dm)(trimmed)) {
        return Some(ResolvedMuteTarget::Channel(channel_id));
    }
    (lookup.find_category)(trimmed).map(ResolvedMuteTarget::Category)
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
        SidebarRow::Draft(_) | SidebarRow::ThreadsView => None,
    }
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
    use kerm_chat_api::models::channel::{Channel, ChannelCategory, ChannelUnreadSummary};
    use uuid::Uuid;

    use super::{MuteLookup, ResolvedMuteTarget, resolve_mute_target};
    use crate::domain::ChannelEntry;

    fn sample_entry(id: u128, name: &str, label: &str) -> Result<ChannelEntry, serde_json::Error> {
        let ch: Channel = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(id),
            "team_id": Uuid::from_u128(100),
            "type": "O",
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
            channel_ids: Vec::new(),
        }
    }

    #[test]
    fn resolve_mute_target_respects_prefix_and_exact_category_precedence()
    -> Result<(), serde_json::Error> {
        let ch_id = Uuid::from_u128(1);
        let dm_id = Uuid::from_u128(2);
        let entries = vec![sample_entry(1, "ops-alerts", "Ops Alerts")?];
        let categories = vec![custom_category("cat-ops", "Ops")];

        let lookup = MuteLookup {
            channel_entries: &entries,
            categories: &categories,
            find_channel: &|q| q.to_lowercase().contains("ops").then_some(ch_id),
            find_dm: &|q| q.to_lowercase().contains("alice").then_some(dm_id),
            find_category: &|q| {
                q.to_lowercase()
                    .contains("op")
                    .then(|| "cat-ops".to_owned())
            },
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
            resolve_mute_target("op", &lookup),
            Some(ResolvedMuteTarget::Category("cat-ops".to_owned()))
        );
        assert_eq!(resolve_mute_target("unknown", &lookup), None);
        Ok(())
    }
}
