//! Sidebar channel partitioning, sorting, custom categories, mute checks, and `/mute` resolution.

pub mod mute;
pub mod sections;

use std::{
    collections::{HashMap, HashSet},
    hash::BuildHasher,
};

use kerm_chat_api::models::{
    channel::{
        Channel, ChannelCategory, ChannelMember, ChannelType, ChannelUnreadSummary,
        compute_channel_unread,
    },
    user::{PresenceState, User},
};
use uuid::Uuid;

pub use self::{
    mute::{
        MuteLookup, ResolvedMuteTarget, blocking_muted_category, resolve_mute_target,
        selected_sidebar_mute_target,
    },
    sections::{
        CUSTOM_SECTION_PREFIX, ChannelSection, SECTION_CHANNELS, SECTION_DIRECT_MESSAGES,
        SECTION_FAVORITES, SECTION_MUTED, append_uncategorized_channels, category_section_meta,
        custom_category_title, custom_section_id, merge_or_push_section, ordered_categories,
        push_channel_section, sort_standard_sections,
    },
};
use crate::{
    domain::{ChannelEntry, effective_mention_count},
    model::dm_peer_id,
};

/// Borrowed workspace data required to partition channels into sidebar sections.
#[derive(Debug)]
pub struct SidebarBuildContext<'a> {
    /// Authenticated user ID, used to resolve 1-on-1 DM peer IDs.
    pub me_id: Option<Uuid>,
    /// All channels in the active workspace.
    pub channels: &'a [Channel],
    /// Channel membership records keyed by channel ID.
    pub members: &'a HashMap<Uuid, ChannelMember>,
    /// Workspace sidebar categories.
    pub categories: &'a [ChannelCategory],
    /// Preferred category ordering from kChat.
    pub category_order: &'a [String],
    /// Cached workspace users keyed by user ID.
    pub users: &'a HashMap<Uuid, User>,
    /// Cached user presence states keyed by user ID.
    pub statuses: &'a HashMap<Uuid, PresenceState>,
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

/// Returns the sidebar section ID that owns `channel_id`, matching [`partition_sidebar_channels`].
#[must_use]
pub fn section_for_channel(channel_id: Uuid, ctx: &SidebarBuildContext<'_>) -> Option<String> {
    let channel = ctx.channels.iter().find(|c| c.id == channel_id)?;
    let muted_cat_ids = muted_category_channel_ids(ctx.categories);
    if is_channel_muted(channel_id, ctx.members, &muted_cat_ids) {
        return Some(SECTION_MUTED.to_owned());
    }
    for cat in ordered_categories(ctx.categories, ctx.category_order) {
        if cat.channel_ids.contains(&channel_id)
            && let Some((id, _)) = category_section_meta(cat)
        {
            return Some(id);
        }
    }
    let fallback = if matches!(channel.kind, ChannelType::Direct | ChannelType::Group) {
        SECTION_DIRECT_MESSAGES
    } else {
        SECTION_CHANNELS
    };
    Some(fallback.to_owned())
}

/// Partitions workspace channels into ordered non-muted sections and a sorted muted list.
#[must_use]
pub fn partition_sidebar_channels(
    ctx: &SidebarBuildContext<'_>,
) -> (Vec<ChannelSection>, Vec<ChannelEntry>) {
    let muted_cat_ids = muted_category_channel_ids(ctx.categories);
    let mut muted = Vec::new();
    let mut remaining = HashMap::new();

    for channel in ctx.channels {
        let is_muted = is_channel_muted(channel.id, ctx.members, &muted_cat_ids);
        let entry = build_channel_entry(channel, is_muted, ctx);
        if is_muted {
            muted.push(entry);
        } else {
            remaining.insert(channel.id, entry);
        }
    }
    muted.sort_by_cached_key(|entry| {
        (
            std::cmp::Reverse(effective_mention_count(&entry.unread)),
            entry.label.to_lowercase(),
            entry.channel.id,
        )
    });

    let mut sections = collect_categorized_sections(ctx, &mut remaining);
    append_uncategorized_channels(&mut sections, remaining);
    sort_standard_sections(&mut sections);
    (sections, muted)
}

/// Builds a [`ChannelEntry`] with computed unread summary and resolved display label.
#[must_use]
pub fn build_channel_entry(
    channel: &Channel,
    muted: bool,
    ctx: &SidebarBuildContext<'_>,
) -> ChannelEntry {
    let unread = ctx
        .members
        .get(&channel.id)
        .map_or_else(ChannelUnreadSummary::default, |member| {
            compute_channel_unread(channel, member)
        });
    let (label, peer_status) = resolve_channel_label(channel, ctx.me_id, ctx.users, ctx.statuses);
    ChannelEntry {
        channel: channel.clone(),
        unread,
        label,
        peer_status,
        muted,
    }
}

/// Resolves a channel's display label and optional 1-on-1 DM peer presence status.
#[must_use]
pub fn resolve_channel_label<S1: BuildHasher, S2: BuildHasher>(
    channel: &Channel,
    me_id: Option<Uuid>,
    users: &HashMap<Uuid, User, S1>,
    statuses: &HashMap<Uuid, PresenceState, S2>,
) -> (String, Option<PresenceState>) {
    if channel.kind == ChannelType::Direct
        && let Some(peer_id) = dm_peer_id(&channel.name, me_id)
    {
        let name = users
            .get(&peer_id)
            .map_or_else(|| channel.name.clone(), |u| u.display_label().to_owned());
        let status = statuses.get(&peer_id).cloned();
        return (name, status);
    }

    let label = if channel.display_name.trim().is_empty() {
        channel.name.clone()
    } else {
        channel.display_name.clone()
    };
    (label, None)
}

fn collect_categorized_sections(
    ctx: &SidebarBuildContext<'_>,
    remaining: &mut HashMap<Uuid, ChannelEntry>,
) -> Vec<ChannelSection> {
    let mut sections = Vec::new();
    for cat in ordered_categories(ctx.categories, ctx.category_order) {
        let Some((id, title)) = category_section_meta(cat) else {
            continue;
        };
        let items: Vec<ChannelEntry> = cat
            .channel_ids
            .iter()
            .filter_map(|ch_id| remaining.remove(ch_id))
            .collect();
        merge_or_push_section(&mut sections, &id, title, items);
    }
    sections
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::channel::{Channel, ChannelUnreadSummary};

    use super::*;
    use crate::domain::{SidebarRow, SidebarSectionTitle};

    #[test]
    fn custom_category_title_sanitizes_and_falls_back_when_blank() {
        assert_eq!(
            custom_category_title("  Project \x1b[31mAlpha\x1b[0m  ", "cat-1"),
            "PROJECT ALPHA"
        );
        assert_eq!(custom_category_title("   \x1b[2J  ", "cat-99"), "CAT-99");
    }

    #[test]
    fn collapsed_channel_section_counts_crt_and_urgent_mentions() -> Result<(), serde_json::Error> {
        let ch: Channel = serde_json::from_str(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general"}"#,
        )?;
        let entry = ChannelEntry {
            channel: ch,
            unread: ChannelUnreadSummary {
                has_unread: true,
                unread_count: 2,
                unread_root_count: 2,
                mention_count: 0,
                mention_root_count: 2,
                urgent_mention_count: 0,
            },
            label: "General".to_owned(),
            peer_status: None,
            muted: false,
        };
        let mut rows = Vec::new();
        push_channel_section(
            &mut rows,
            SECTION_CHANNELS,
            SidebarSectionTitle::Channels,
            vec![entry],
            true,
        );
        assert_eq!(rows.len(), 1);
        assert!(matches!(
            &rows[0],
            SidebarRow::Header(header) if header.collapsed && header.unread_mentions == 2
        ));
        Ok(())
    }

    fn muted_entry(
        id: u128,
        name: &str,
        unread_count: u64,
        mention_count: u64,
    ) -> Result<ChannelEntry, serde_json::Error> {
        let ch: Channel = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(id),
            "team_id": Uuid::from_u128(100),
            "type": "O",
            "display_name": name,
            "name": name.to_lowercase(),
        }))?;
        Ok(ChannelEntry {
            channel: ch,
            unread: ChannelUnreadSummary {
                has_unread: unread_count > 0,
                unread_count,
                unread_root_count: unread_count,
                mention_count,
                mention_root_count: mention_count,
                urgent_mention_count: 0,
            },
            label: name.to_owned(),
            peer_status: None,
            muted: true,
        })
    }

    #[test]
    fn collapsed_muted_section_suppresses_plain_unreads_but_keeps_mentions()
    -> Result<(), serde_json::Error> {
        let entries = vec![
            muted_entry(1, "Noisy", 5, 0)?,
            muted_entry(2, "Alerts", 3, 1)?,
        ];
        let mut rows = Vec::new();
        push_channel_section(
            &mut rows,
            SECTION_MUTED,
            SidebarSectionTitle::Muted,
            entries,
            true,
        );
        assert!(matches!(
            &rows[0],
            SidebarRow::Header(header)
                if header.collapsed
                    && header.item_count == 2
                    && header.unread_count == 0
                    && header.unread_mentions == 1
        ));
        Ok(())
    }
}
