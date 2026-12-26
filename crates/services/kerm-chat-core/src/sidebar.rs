//! Sidebar channel partitioning, sorting, custom categories, mute checks, and `/mute` resolution.

pub mod context;
pub mod manage;
pub mod move_mode;
pub mod mute;
pub mod pagination;
pub mod resolve;
pub mod sections;
pub mod visibility;

use std::{
    collections::{HashMap, HashSet},
    hash::BuildHasher,
};

use kerm_chat_api::models::{
    channel::{
        CategorySorting, Channel, ChannelCategory, ChannelMember, ChannelType,
        ChannelUnreadSummary, compute_channel_unread,
    },
    user::{PresenceState, User},
};
use uuid::Uuid;

pub use self::{
    context::{
        SidebarMenuAction, SidebarRowContext, available_sidebar_actions,
        resolve_sidebar_row_context,
    },
    manage::{
        CategoryRollbackPatch, FavoriteTogglePlan, MoveTarget, SHOW_UNREAD_SECTION_PREF,
        SIDEBAR_SETTINGS_CATEGORY, SingleCategoryMutation, apply_category_rollback,
        apply_channels_marked_read, apply_confirmed_batch_categories_update,
        apply_confirmed_categories_update, apply_confirmed_category_create,
        apply_confirmed_category_delete, apply_confirmed_category_order,
        apply_optimistic_categories_update, apply_optimistic_category_rename,
        apply_optimistic_category_sort, build_show_unread_section_pref, category_quota_reached,
        default_category_kind, eligible_move_targets, is_channel_favorited,
        is_compatible_move_target, parse_show_unread_section_pref, plan_favorite_toggle,
        plan_move_channel, plan_reorder_category, resolve_move_target,
        unread_channel_ids_in_section, validate_category_name,
    },
    move_mode::{SidebarMoveCommit, SidebarMoveSession, SidebarMoveTarget},
    mute::{
        MuteLookup, ResolvedMuteTarget, blocking_muted_category, resolve_mute_target,
        selected_sidebar_mute_target,
    },
    pagination::{
        SidebarSectionEmitConfig, bump_section_visible_limit, ensure_section_limit,
        first_newly_revealed_row, push_sidebar_sections, required_section_limit_for_channel,
        section_visible_limit, visible_channel_rows_in_section,
    },
    resolve::{resolve_category_by_query, resolve_section_by_query},
    sections::{
        CUSTOM_SECTION_PREFIX, CategoryCollapseChange, ChannelSection, SECTION_CHANNELS,
        SECTION_DIRECT_MESSAGES, SECTION_FAVORITES, SECTION_MUTED, SECTION_UNREADS,
        SELECTABLE_CATEGORY_SORTINGS, SIDEBAR_SECTION_EXPAND_STEP, SIDEBAR_SECTION_INITIAL_LIMIT,
        SectionCollapseState, SectionPushOptions, append_uncategorized_channels,
        apply_confirmed_category_update, category_matches_section_id, category_section_meta,
        custom_category_title, custom_section_id, effective_section_sorting,
        filter_unread_sections, is_section_collapsed, merge_or_push_section, ordered_categories,
        push_channel_section, set_section_collapsed, sort_sections,
    },
    visibility::{
        ConversationVisibilityUpdate, DIRECT_CHANNEL_SHOW_CATEGORY, GROUP_CHANNEL_SHOW_CATEGORY,
        HiddenConversations, build_conversation_visibility_pref,
        parse_conversation_visibility_pref, parse_hidden_conversations,
    },
};
use crate::{
    domain::{ChannelEntry, SidebarSectionTitle, effective_mention_count},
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
    /// When `true`, lifts all unread channels (and muted channels with mentions) into a top
    /// `UNREADS` section placed before `FAVORITES`.
    pub show_unread_section: bool,
    /// Hidden 1-on-1 DM peers and group message channels excluded from all sidebar sections.
    pub hidden_conversations: &'a HiddenConversations,
}

/// Returns `true` when `entry` has unread activity that should be surfaced by unread navigation.
///
/// Mentions (including CRT root mentions and urgent mentions) always count even when the channel
/// is muted; plain unread messages count only when the channel is not muted.
#[must_use]
pub fn is_channel_entry_unread(entry: &ChannelEntry) -> bool {
    effective_mention_count(&entry.unread) > 0 || (!entry.muted && entry.unread.has_unread)
}

/// Finds the next (`forward = true`) or previous (`forward = false`) unread channel in `entries`
/// with wrap-around, returning `None` if no unread channel other than `current_id` exists.
#[must_use]
pub fn find_adjacent_unread_channel(
    entries: &[ChannelEntry],
    current_id: Option<Uuid>,
    forward: bool,
) -> Option<Uuid> {
    let len = entries.len();
    if len == 0 {
        return None;
    }
    if let Some(idx) = current_id.and_then(|id| entries.iter().position(|e| e.channel.id == id)) {
        for step in 1..len {
            let pos = if forward {
                (idx + step) % len
            } else {
                (idx + len - step) % len
            };
            let entry = &entries[pos];
            if is_channel_entry_unread(entry) && Some(entry.channel.id) != current_id {
                return Some(entry.channel.id);
            }
        }
        return None;
    }
    if forward {
        entries
            .iter()
            .find(|e| is_channel_entry_unread(e) && Some(e.channel.id) != current_id)
            .map(|e| e.channel.id)
    } else {
        entries
            .iter()
            .rev()
            .find(|e| is_channel_entry_unread(e) && Some(e.channel.id) != current_id)
            .map(|e| e.channel.id)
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

/// Returns the sidebar section ID that owns `channel_id`, matching [`partition_sidebar_channels`].
#[must_use]
pub fn section_for_channel(channel_id: Uuid, ctx: &SidebarBuildContext<'_>) -> Option<String> {
    let channel = ctx.channels.iter().find(|c| c.id == channel_id)?;
    if ctx
        .hidden_conversations
        .is_channel_hidden(channel, ctx.me_id)
    {
        return None;
    }
    let muted_cat_ids = muted_category_channel_ids(ctx.categories);
    let is_muted = is_channel_muted(channel_id, ctx.members, &muted_cat_ids);
    if ctx.show_unread_section {
        let entry = build_channel_entry(channel, is_muted, ctx);
        if is_channel_entry_unread(&entry) {
            return Some(SECTION_UNREADS.to_owned());
        }
    }
    let muted_custom_ids = muted_custom_category_channel_ids(ctx.categories);
    if is_muted && !muted_custom_ids.contains(&channel_id) {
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

/// Partitions workspace channels into ordered sections and a sorted individually-muted list.
///
/// Channels belonging to a muted custom category stay in place inside their custom category
/// section (with `muted = true` on both the entries and the section header), while individually
/// muted channels outside muted custom categories are grouped into the returned muted list.
/// When `ctx.show_unread_section` is `true`, channels matching [`is_channel_entry_unread`] are
/// lifted into a top [`SECTION_UNREADS`] section (sorted by recency) instead of appearing in
/// their original categories.
#[must_use]
pub fn partition_sidebar_channels(
    ctx: &SidebarBuildContext<'_>,
) -> (Vec<ChannelSection>, Vec<ChannelEntry>) {
    let muted_cat_ids = muted_category_channel_ids(ctx.categories);
    let muted_custom_ids = muted_custom_category_channel_ids(ctx.categories);
    let mut unreads = Vec::new();
    let mut muted = Vec::new();
    let mut remaining = HashMap::new();

    for channel in ctx.channels {
        if ctx
            .hidden_conversations
            .is_channel_hidden(channel, ctx.me_id)
        {
            continue;
        }
        let is_muted = is_channel_muted(channel.id, ctx.members, &muted_cat_ids);
        let entry = build_channel_entry(channel, is_muted, ctx);
        if ctx.show_unread_section && is_channel_entry_unread(&entry) {
            unreads.push(entry);
        } else if is_muted && !muted_custom_ids.contains(&channel.id) {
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
    if !unreads.is_empty() {
        sections.insert(
            0,
            ChannelSection {
                id: SECTION_UNREADS.to_owned(),
                title: SidebarSectionTitle::Unreads,
                items: unreads,
                muted: false,
                sorting: CategorySorting::Recent,
            },
        );
    }
    sort_sections(&mut sections);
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
        merge_or_push_section(
            &mut sections,
            ChannelSection {
                id,
                title,
                items,
                muted: cat.kind == "custom" && cat.muted,
                sorting: cat.sorting,
            },
        );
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
            ChannelSection {
                id: SECTION_CHANNELS.to_owned(),
                title: SidebarSectionTitle::Channels,
                items: vec![entry],
                muted: false,
                sorting: CategorySorting::Default,
            },
            SectionPushOptions {
                collapsed: true,
                ..SectionPushOptions::default()
            },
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
            ChannelSection {
                id: SECTION_MUTED.to_owned(),
                title: SidebarSectionTitle::Muted,
                items: entries,
                muted: false,
                sorting: CategorySorting::Default,
            },
            SectionPushOptions {
                collapsed: true,
                ..SectionPushOptions::default()
            },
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

    fn sample_channel(id: u128, name: &str) -> Result<Channel, serde_json::Error> {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(id), "team_id": Uuid::from_u128(100),
            "type": "O", "display_name": name, "name": name.to_lowercase()
        }))
    }

    #[test]
    fn muted_custom_category_stays_in_place_while_individually_muted_channels_go_to_muted()
    -> Result<(), Box<dyn std::error::Error>> {
        let (ch_alerts, ch_noisy, ch_gen) = (
            sample_channel(10, "Alerts")?,
            sample_channel(11, "Noisy")?,
            sample_channel(12, "General")?,
        );
        let mut members = HashMap::new();
        members.insert(
            ch_noisy.id,
            serde_json::from_value(serde_json::json!({
                "channel_id": ch_noisy.id, "user_id": Uuid::from_u128(1),
                "notify_props": { "mark_unread": "mention" }
            }))?,
        );
        let categories: Vec<ChannelCategory> = serde_json::from_value(serde_json::json!([
            {"id": "cat-ops", "type": "custom", "display_name": "Ops", "muted": true, "channel_ids": [ch_alerts.id]},
            {"id": "cat-ch", "type": "channels", "display_name": "Channels", "channel_ids": [ch_gen.id, ch_noisy.id]}
        ]))?;
        let channels = vec![ch_alerts.clone(), ch_noisy.clone(), ch_gen];
        let (users, statuses) = (HashMap::new(), HashMap::new());
        let hidden = HiddenConversations::default();
        let ctx = SidebarBuildContext {
            me_id: None,
            channels: &channels,
            members: &members,
            categories: &categories,
            category_order: &["cat-ops".to_owned(), "cat-ch".to_owned()],
            users: &users,
            statuses: &statuses,
            show_unread_section: false,
            hidden_conversations: &hidden,
        };

        let (sections, muted) = partition_sidebar_channels(&ctx);
        let ops = sections
            .iter()
            .find(|s| s.id == "cat:cat-ops")
            .ok_or("muted custom category must remain in sections")?;
        assert!(ops.muted && ops.items.len() == 1);
        assert!(ops.items[0].channel.id == ch_alerts.id && ops.items[0].muted);
        assert_eq!(muted.len(), 1);
        assert_eq!(muted[0].channel.id, ch_noisy.id);
        assert_eq!(
            section_for_channel(ch_alerts.id, &ctx).as_deref(),
            Some("cat:cat-ops")
        );
        assert_eq!(
            section_for_channel(ch_noisy.id, &ctx).as_deref(),
            Some(SECTION_MUTED)
        );
        Ok(())
    }

    #[test]
    fn category_matches_section_id_handles_standard_and_custom_kinds()
    -> Result<(), serde_json::Error> {
        let cats: Vec<ChannelCategory> = serde_json::from_value(serde_json::json!([
            {"id": "fav_1", "type": "favorites", "display_name": "Favorites"},
            {"id": "ch_1", "type": "channels", "display_name": "Channels"},
            {"id": "dm_1", "type": "direct_messages", "display_name": "Direct Messages"},
            {"id": "custom_42", "type": "custom", "display_name": "Team"}
        ]))?;
        assert!(category_matches_section_id(&cats[0], SECTION_FAVORITES));
        assert!(!category_matches_section_id(&cats[0], SECTION_CHANNELS));
        assert!(category_matches_section_id(&cats[1], SECTION_CHANNELS));
        assert!(category_matches_section_id(
            &cats[2],
            SECTION_DIRECT_MESSAGES
        ));
        assert!(category_matches_section_id(&cats[3], "cat:custom_42"));
        assert!(!category_matches_section_id(&cats[3], "cat:other"));
        assert!(!category_matches_section_id(&cats[3], SECTION_MUTED));
        Ok(())
    }

    fn channel_entry_with_unread(
        id: u128,
        name: &str,
        muted: bool,
        unread: ChannelUnreadSummary,
    ) -> Result<ChannelEntry, serde_json::Error> {
        Ok(ChannelEntry {
            channel: sample_channel(id, name)?,
            unread,
            label: name.to_owned(),
            peer_status: None,
            muted,
        })
    }

    #[test]
    fn is_channel_entry_unread_respects_mute_and_mentions() -> Result<(), serde_json::Error> {
        let read = channel_entry_with_unread(1, "Read", false, ChannelUnreadSummary::default())?;
        assert!(!is_channel_entry_unread(&read));

        let unmuted_unread = channel_entry_with_unread(
            2,
            "Unmuted",
            false,
            ChannelUnreadSummary {
                has_unread: true,
                unread_count: 3,
                ..ChannelUnreadSummary::default()
            },
        )?;
        assert!(is_channel_entry_unread(&unmuted_unread));

        let muted_plain = muted_entry(3, "MutedPlain", 5, 0)?;
        assert!(!is_channel_entry_unread(&muted_plain));

        let muted_mention = muted_entry(4, "MutedMention", 2, 1)?;
        assert!(is_channel_entry_unread(&muted_mention));

        let muted_root_mention = channel_entry_with_unread(
            5,
            "MutedRootMention",
            true,
            ChannelUnreadSummary {
                mention_root_count: 1,
                ..ChannelUnreadSummary::default()
            },
        )?;
        assert!(is_channel_entry_unread(&muted_root_mention));

        let muted_urgent = channel_entry_with_unread(
            6,
            "MutedUrgent",
            true,
            ChannelUnreadSummary {
                urgent_mention_count: 1,
                ..ChannelUnreadSummary::default()
            },
        )?;
        assert!(is_channel_entry_unread(&muted_urgent));
        Ok(())
    }

    #[test]
    fn find_adjacent_unread_channel_wraps_and_handles_edge_cases() -> Result<(), serde_json::Error>
    {
        assert_eq!(find_adjacent_unread_channel(&[], None, true), None);
        assert_eq!(find_adjacent_unread_channel(&[], None, false), None);

        let a = channel_entry_with_unread(1, "A", false, ChannelUnreadSummary::default())?;
        let b = channel_entry_with_unread(
            2,
            "B",
            false,
            ChannelUnreadSummary {
                has_unread: true,
                unread_count: 1,
                ..ChannelUnreadSummary::default()
            },
        )?;
        let c = muted_entry(3, "C", 4, 0)?;
        let d = muted_entry(4, "D", 1, 2)?;
        let entries = vec![a.clone(), b.clone(), c, d.clone()];
        let (a_id, b_id, d_id) = (a.channel.id, b.channel.id, d.channel.id);

        for (current, forward, expected) in [
            (None, true, Some(b_id)),
            (None, false, Some(d_id)),
            (Some(a_id), true, Some(b_id)),
            (Some(a_id), false, Some(d_id)),
            (Some(b_id), true, Some(d_id)),
            (Some(d_id), true, Some(b_id)),
            (Some(b_id), false, Some(d_id)),
            (Some(d_id), false, Some(b_id)),
        ] {
            assert_eq!(
                find_adjacent_unread_channel(&entries, current, forward),
                expected
            );
        }

        let single_unread = vec![a, b];
        assert_eq!(
            find_adjacent_unread_channel(&single_unread, Some(b_id), true),
            None
        );
        assert_eq!(
            find_adjacent_unread_channel(&single_unread, Some(b_id), false),
            None
        );
        Ok(())
    }

    fn unread_entry(id: u128, name: &str) -> Result<ChannelEntry, serde_json::Error> {
        channel_entry_with_unread(
            id,
            name,
            false,
            ChannelUnreadSummary {
                has_unread: true,
                unread_count: 2,
                ..ChannelUnreadSummary::default()
            },
        )
    }

    #[test]
    fn filter_unread_sections_retains_unreads_mentions_and_active_anchor()
    -> Result<(), serde_json::Error> {
        let read_ch = channel_entry_with_unread(1, "Read", false, ChannelUnreadSummary::default())?;
        let unread_ch = unread_entry(2, "Unread")?;
        let dm_read =
            channel_entry_with_unread(3, "Alice", false, ChannelUnreadSummary::default())?;
        let muted_plain = muted_entry(4, "Noisy", 5, 0)?;
        let muted_mention = muted_entry(5, "Alerts", 1, 1)?;
        let (unread_id, dm_id, muted_plain_id, muted_mention_id) = (
            unread_ch.channel.id,
            dm_read.channel.id,
            muted_plain.channel.id,
            muted_mention.channel.id,
        );
        let make_sections = || {
            vec![
                ChannelSection {
                    id: SECTION_CHANNELS.to_owned(),
                    title: SidebarSectionTitle::Channels,
                    items: vec![read_ch.clone(), unread_ch.clone()],
                    muted: false,
                    sorting: CategorySorting::Default,
                },
                ChannelSection {
                    id: SECTION_DIRECT_MESSAGES.to_owned(),
                    title: SidebarSectionTitle::DirectMessages,
                    items: vec![dm_read.clone()],
                    muted: false,
                    sorting: CategorySorting::Default,
                },
            ]
        };
        let make_muted = || vec![muted_plain.clone(), muted_mention.clone()];

        let (sections, muted) = filter_unread_sections(make_sections(), make_muted(), None);
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].items[0].channel.id, unread_id);
        assert_eq!(muted.len(), 1);
        assert_eq!(muted[0].channel.id, muted_mention_id);

        let (sections, muted) = filter_unread_sections(make_sections(), make_muted(), Some(dm_id));
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[1].items[0].channel.id, dm_id);
        assert_eq!(muted.len(), 1);

        let (_sections, muted) =
            filter_unread_sections(make_sections(), make_muted(), Some(muted_plain_id));
        assert_eq!(muted.len(), 2);
        assert_eq!(muted[0].channel.id, muted_plain_id);
        Ok(())
    }

    #[test]
    fn filter_unread_sections_handles_all_read_workspace() -> Result<(), serde_json::Error> {
        let read_ch = channel_entry_with_unread(1, "Read", false, ChannelUnreadSummary::default())?;
        let muted_plain = muted_entry(4, "Noisy", 5, 0)?;
        let read_id = read_ch.channel.id;
        let all_read = vec![ChannelSection {
            id: SECTION_CHANNELS.to_owned(),
            title: SidebarSectionTitle::Channels,
            items: vec![read_ch],
            muted: false,
            sorting: CategorySorting::Default,
        }];

        let (empty_sections, empty_muted) =
            filter_unread_sections(all_read.clone(), vec![muted_plain], None);
        assert!(empty_sections.is_empty());
        assert!(empty_muted.is_empty());

        let (anchored_sections, anchored_muted) =
            filter_unread_sections(all_read, Vec::new(), Some(read_id));
        assert_eq!(anchored_sections.len(), 1);
        assert_eq!(anchored_sections[0].items[0].channel.id, read_id);
        assert!(anchored_muted.is_empty());
        Ok(())
    }

    fn read_entries(count: usize) -> Result<Vec<ChannelEntry>, serde_json::Error> {
        (1..=count)
            .map(|i| {
                channel_entry_with_unread(
                    i as u128,
                    &format!("ch-{i:02}"),
                    false,
                    ChannelUnreadSummary::default(),
                )
            })
            .collect()
    }

    fn push_read_channels_section(
        count: usize,
        visible_limit: Option<usize>,
    ) -> Result<Vec<SidebarRow>, serde_json::Error> {
        let mut rows = Vec::new();
        push_channel_section(
            &mut rows,
            ChannelSection {
                id: SECTION_CHANNELS.to_owned(),
                title: SidebarSectionTitle::Channels,
                items: read_entries(count)?,
                muted: false,
                sorting: CategorySorting::Default,
            },
            SectionPushOptions {
                collapsed: false,
                visible_limit,
                active_channel_id: None,
            },
        );
        Ok(rows)
    }

    #[test]
    fn push_channel_section_paginates_and_preserves_header_totals() -> Result<(), serde_json::Error>
    {
        // <= 15 items: all emitted, no ShowMore.
        let rows = push_read_channels_section(
            SIDEBAR_SECTION_INITIAL_LIMIT,
            Some(SIDEBAR_SECTION_INITIAL_LIMIT),
        )?;
        assert_eq!(rows.len(), 1 + SIDEBAR_SECTION_INITIAL_LIMIT);
        assert!(
            !rows
                .iter()
                .any(|r| matches!(r, SidebarRow::ShowMore { .. }))
        );

        // > 15 items: first 15 emitted + ShowMore(+remaining), header reflects full total.
        let rows = push_read_channels_section(25, Some(SIDEBAR_SECTION_INITIAL_LIMIT))?;
        assert_eq!(rows.len(), 1 + SIDEBAR_SECTION_INITIAL_LIMIT + 1);
        assert!(matches!(
            &rows[0],
            SidebarRow::Header(h) if h.item_count == 25 && !h.collapsed
        ));
        assert!(matches!(
            rows.last(),
            Some(SidebarRow::ShowMore { section_id, remaining: 10 }) if section_id == SECTION_CHANNELS
        ));

        // Expanding limit by +20 (to 35) removes ShowMore.
        let expanded = push_read_channels_section(
            25,
            Some(SIDEBAR_SECTION_INITIAL_LIMIT + SIDEBAR_SECTION_EXPAND_STEP),
        )?;
        assert_eq!(expanded.len(), 1 + 25);
        assert!(
            !expanded
                .iter()
                .any(|r| matches!(r, SidebarRow::ShowMore { .. }))
        );
        Ok(())
    }

    #[test]
    fn push_channel_section_always_shows_unread_mentioned_and_active_past_limit()
    -> Result<(), serde_json::Error> {
        let mut items = read_entries(20)?;
        // Item at idx 16 (17th) is unread, idx 17 (18th) is muted with mention, idx 18 (19th) is active.
        items[16].unread.has_unread = true;
        items[16].unread.unread_count = 2;
        items[17].muted = true;
        items[17].unread.mention_root_count = 1;
        let unread_id = items[16].channel.id;
        let mentioned_id = items[17].channel.id;
        let active_id = items[18].channel.id;

        let mut rows = Vec::new();
        push_channel_section(
            &mut rows,
            ChannelSection {
                id: SECTION_CHANNELS.to_owned(),
                title: SidebarSectionTitle::Channels,
                items,
                muted: false,
                sorting: CategorySorting::Default,
            },
            SectionPushOptions {
                collapsed: false,
                visible_limit: Some(SIDEBAR_SECTION_INITIAL_LIMIT),
                active_channel_id: Some(active_id),
            },
        );
        // Header: full totals (20 items, 1 unmuted unread, 1 mention).
        assert!(matches!(
            &rows[0],
            SidebarRow::Header(h)
                if h.item_count == 20 && h.unread_count == 1 && h.unread_mentions == 1
        ));
        let channel_ids: Vec<Uuid> = rows
            .iter()
            .filter_map(|r| match r {
                SidebarRow::Channel(e) => Some(e.channel.id),
                _ => None,
            })
            .collect();
        // 15 initial + 3 exceptions (unread, mentioned, active) = 18 visible, 2 hidden.
        assert_eq!(channel_ids.len(), 18);
        assert_eq!(channel_ids[15], unread_id);
        assert_eq!(channel_ids[16], mentioned_id);
        assert_eq!(channel_ids[17], active_id);
        assert!(matches!(
            rows.last(),
            Some(SidebarRow::ShowMore { section_id, remaining: 2 }) if section_id == SECTION_CHANNELS
        ));
        Ok(())
    }

    #[test]
    fn push_channel_section_bypasses_when_limit_none_or_collapsed() -> Result<(), serde_json::Error>
    {
        let mut rows_unbounded = Vec::new();
        push_channel_section(
            &mut rows_unbounded,
            ChannelSection {
                id: SECTION_CHANNELS.to_owned(),
                title: SidebarSectionTitle::Channels,
                items: read_entries(22)?,
                muted: false,
                sorting: CategorySorting::Default,
            },
            SectionPushOptions {
                collapsed: false,
                visible_limit: None,
                active_channel_id: None,
            },
        );
        assert_eq!(rows_unbounded.len(), 1 + 22);
        assert!(
            !rows_unbounded
                .iter()
                .any(|r| matches!(r, SidebarRow::ShowMore { .. }))
        );

        let mut rows_collapsed = Vec::new();
        push_channel_section(
            &mut rows_collapsed,
            ChannelSection {
                id: SECTION_CHANNELS.to_owned(),
                title: SidebarSectionTitle::Channels,
                items: read_entries(22)?,
                muted: false,
                sorting: CategorySorting::Default,
            },
            SectionPushOptions {
                collapsed: true,
                visible_limit: Some(SIDEBAR_SECTION_INITIAL_LIMIT),
                active_channel_id: None,
            },
        );
        assert_eq!(rows_collapsed.len(), 1);
        assert!(
            matches!(&rows_collapsed[0], SidebarRow::Header(h) if h.collapsed && h.item_count == 22)
        );
        Ok(())
    }

    #[test]
    fn push_channel_section_keeps_empty_custom_categories_visible_only() {
        let mut rows = Vec::new();
        push_channel_section(
            &mut rows,
            ChannelSection {
                id: SECTION_FAVORITES.to_owned(),
                title: SidebarSectionTitle::Favorites,
                items: Vec::new(),
                muted: false,
                sorting: CategorySorting::Default,
            },
            SectionPushOptions::default(),
        );
        assert!(rows.is_empty());

        push_channel_section(
            &mut rows,
            ChannelSection {
                id: custom_section_id("cat-empty"),
                title: SidebarSectionTitle::Custom("EMPTY".to_owned()),
                items: Vec::new(),
                muted: false,
                sorting: CategorySorting::Default,
            },
            SectionPushOptions::default(),
        );
        assert_eq!(rows.len(), 1);
        assert!(matches!(
            &rows[0],
            SidebarRow::Header(h) if h.id == "cat:cat-empty" && h.item_count == 0
        ));
    }

    #[test]
    fn per_category_sorting_honors_defaults_and_explicit_overrides() -> Result<(), serde_json::Error>
    {
        let make_ch = |id: u128, name: &str, last_post_at: u64| -> Result<Channel, _> {
            serde_json::from_value(serde_json::json!({
                "id": Uuid::from_u128(id),
                "team_id": Uuid::from_u128(100),
                "type": "O",
                "display_name": name,
                "name": name.to_lowercase(),
                "last_post_at": last_post_at,
            }))
        };
        let zeta = make_ch(1, "Zeta", 300)?;
        let alpha = make_ch(2, "Alpha", 100)?;
        let mid = make_ch(3, "Mid", 200)?;
        let channels = vec![zeta.clone(), alpha.clone(), mid.clone()];
        let (members, users, statuses) = (HashMap::new(), HashMap::new(), HashMap::new());
        let hidden = HiddenConversations::default();

        let run = |sorting: &str| -> Result<Vec<Uuid>, serde_json::Error> {
            let categories: Vec<ChannelCategory> = serde_json::from_value(serde_json::json!([{
                "id": "c1",
                "type": "custom",
                "display_name": "Ops",
                "sorting": sorting,
                "channel_ids": [zeta.id, alpha.id, mid.id],
            }]))?;
            let ctx = SidebarBuildContext {
                me_id: None,
                channels: &channels,
                members: &members,
                categories: &categories,
                category_order: &["c1".to_owned()],
                users: &users,
                statuses: &statuses,
                show_unread_section: false,
                hidden_conversations: &hidden,
            };
            let (sections, _) = partition_sidebar_channels(&ctx);
            Ok(sections[0].items.iter().map(|e| e.channel.id).collect())
        };

        // Default on custom -> Manual (preserves server channel_ids order).
        assert_eq!(run("")?, vec![zeta.id, alpha.id, mid.id]);
        assert_eq!(run("manual")?, vec![zeta.id, alpha.id, mid.id]);
        assert_eq!(run("alpha")?, vec![alpha.id, mid.id, zeta.id]);
        assert_eq!(run("recent")?, vec![zeta.id, mid.id, alpha.id]);
        Ok(())
    }

    fn make_timed_channel(
        id: u128,
        name: &str,
        last_post_at: u64,
    ) -> Result<Channel, serde_json::Error> {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(id),
            "team_id": Uuid::from_u128(100),
            "type": "O",
            "display_name": name,
            "name": name.to_lowercase(),
            "last_post_at": last_post_at,
            "total_msg_count": 5,
            "total_msg_count_root": 5,
        }))
    }

    fn make_member(
        channel_id: Uuid,
        msg_count_root: u64,
        mention_count_root: u64,
        muted: bool,
    ) -> Result<ChannelMember, serde_json::Error> {
        let notify = if muted {
            serde_json::json!({ "mark_unread": "mention" })
        } else {
            serde_json::json!({})
        };
        serde_json::from_value(serde_json::json!({
            "channel_id": channel_id,
            "user_id": Uuid::from_u128(9),
            "msg_count_root": msg_count_root,
            "mention_count_root": mention_count_root,
            "notify_props": notify,
        }))
    }

    fn make_typed_channel(
        id: u128,
        kind: &str,
        name: &str,
        display_name: &str,
        total_msg_count_root: u64,
    ) -> Result<Channel, serde_json::Error> {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(id),
            "team_id": Uuid::from_u128(100),
            "type": kind,
            "display_name": display_name,
            "name": name,
            "total_msg_count_root": total_msg_count_root
        }))
    }

    #[derive(Default)]
    struct TestSidebarFixture {
        me_id: Option<Uuid>,
        channels: Vec<Channel>,
        members: HashMap<Uuid, ChannelMember>,
        categories: Vec<ChannelCategory>,
        order: Vec<String>,
        users: HashMap<Uuid, User>,
        statuses: HashMap<Uuid, PresenceState>,
        hidden: HiddenConversations,
    }

    impl TestSidebarFixture {
        fn ctx(&self) -> SidebarBuildContext<'_> {
            SidebarBuildContext {
                me_id: self.me_id,
                channels: &self.channels,
                members: &self.members,
                categories: &self.categories,
                category_order: &self.order,
                users: &self.users,
                statuses: &self.statuses,
                show_unread_section: true,
                hidden_conversations: &self.hidden,
            }
        }
    }

    #[test]
    fn show_unread_section_lifts_unreads_and_muted_mentions_to_top_without_duplicating()
    -> Result<(), serde_json::Error> {
        let (unread_old, read_ch, muted_mention, muted_plain) = (
            make_timed_channel(1, "OldUnread", 100)?,
            make_timed_channel(2, "Read", 200)?,
            make_timed_channel(3, "Alerts", 300)?,
            make_timed_channel(4, "Noisy", 400)?,
        );
        let fixture = TestSidebarFixture {
            me_id: None,
            channels: vec![
                unread_old.clone(),
                read_ch.clone(),
                muted_mention.clone(),
                muted_plain.clone(),
            ],
            members: HashMap::from([
                (unread_old.id, make_member(unread_old.id, 2, 0, false)?),
                (read_ch.id, make_member(read_ch.id, 5, 0, false)?),
                (muted_mention.id, make_member(muted_mention.id, 5, 1, true)?),
                (muted_plain.id, make_member(muted_plain.id, 1, 0, true)?),
            ]),
            categories: serde_json::from_value(serde_json::json!([
                {"id": "fav", "type": "favorites", "display_name": "Favorites", "channel_ids": [unread_old.id, read_ch.id]},
                {"id": "ch", "type": "channels", "display_name": "Channels", "channel_ids": [muted_mention.id, muted_plain.id]}
            ]))?,
            order: vec!["fav".to_owned(), "ch".to_owned()],
            users: HashMap::new(),
            statuses: HashMap::new(),
            hidden: HiddenConversations::default(),
        };
        let ctx = fixture.ctx();
        let (sections, muted) = partition_sidebar_channels(&ctx);
        let ids = |s: &ChannelSection| s.items.iter().map(|e| e.channel.id).collect::<Vec<_>>();
        assert_eq!(sections[0].id, SECTION_UNREADS);
        assert_eq!(ids(&sections[0]), vec![muted_mention.id, unread_old.id]);
        assert_eq!(
            sections.iter().find(|s| s.id == SECTION_FAVORITES).map(ids),
            Some(vec![read_ch.id])
        );
        assert_eq!(muted.len(), 1);
        assert_eq!(muted[0].channel.id, muted_plain.id);
        for (ch_id, expected) in [
            (unread_old.id, SECTION_UNREADS),
            (muted_mention.id, SECTION_UNREADS),
            (read_ch.id, SECTION_FAVORITES),
            (muted_plain.id, SECTION_MUTED),
        ] {
            assert_eq!(section_for_channel(ch_id, &ctx).as_deref(), Some(expected));
        }
        Ok(())
    }

    fn hidden_dm_gm_fixture() -> Result<TestSidebarFixture, serde_json::Error> {
        let (me, peer_hidden, peer_visible) =
            (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let (dm_hid, dm_vis, gm_hid, gm_vis, pub_id) = (
            Uuid::from_u128(10),
            Uuid::from_u128(11),
            Uuid::from_u128(12),
            Uuid::from_u128(13),
            Uuid::from_u128(14),
        );
        Ok(TestSidebarFixture {
            me_id: Some(me),
            channels: vec![
                make_typed_channel(10, "D", &format!("{me}__{peer_hidden}"), "", 5)?,
                make_typed_channel(11, "D", &format!("{me}__{peer_visible}"), "", 0)?,
                make_typed_channel(12, "G", "gm-hidden", "alice, bob", 5)?,
                make_typed_channel(13, "G", "gm-visible", "carol, dave", 0)?,
                sample_channel(14, "General")?,
            ],
            members: HashMap::from([
                (dm_hid, make_member(dm_hid, 1, 1, false)?),
                (gm_hid, make_member(gm_hid, 1, 0, true)?),
            ]),
            categories: serde_json::from_value(serde_json::json!([
                {"id": "fav", "type": "favorites", "display_name": "Favorites", "channel_ids": [dm_hid]},
                {"id": "cust", "type": "custom", "display_name": "Team", "channel_ids": [gm_hid]},
                {"id": "dm", "type": "direct_messages", "display_name": "Direct Messages", "channel_ids": [dm_vis, gm_vis]},
                {"id": "ch", "type": "channels", "display_name": "Channels", "channel_ids": [pub_id]}
            ]))?,
            order: ["fav", "cust", "dm", "ch"].map(str::to_owned).to_vec(),
            hidden: HiddenConversations {
                hidden_direct_peers: HashSet::from([peer_hidden]),
                hidden_group_channels: HashSet::from([gm_hid]),
            },
            ..TestSidebarFixture::default()
        })
    }

    #[test]
    fn hidden_dms_and_gms_are_excluded_from_all_sidebar_sections() -> Result<(), serde_json::Error>
    {
        let fixture = hidden_dm_gm_fixture()?;
        let ctx = fixture.ctx();
        let (sections, muted) = partition_sidebar_channels(&ctx);
        let ids: HashSet<Uuid> = sections
            .iter()
            .flat_map(|s| &s.items)
            .chain(&muted)
            .map(|e| e.channel.id)
            .collect();
        assert_eq!(
            ids,
            HashSet::from([
                Uuid::from_u128(11),
                Uuid::from_u128(13),
                Uuid::from_u128(14),
            ])
        );
        for (ch_id, expected) in [
            (Uuid::from_u128(10), None),
            (Uuid::from_u128(12), None),
            (Uuid::from_u128(11), Some(SECTION_DIRECT_MESSAGES)),
            (Uuid::from_u128(13), Some(SECTION_DIRECT_MESSAGES)),
        ] {
            assert_eq!(section_for_channel(ch_id, &ctx).as_deref(), expected);
        }
        Ok(())
    }
}
