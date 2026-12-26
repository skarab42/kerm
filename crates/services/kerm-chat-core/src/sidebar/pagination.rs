//! UI-agnostic progressive sidebar section pagination helpers.

use std::{
    collections::{HashMap, HashSet},
    hash::BuildHasher,
};

use kerm_chat_api::models::channel::{CategorySorting, ChannelCategory};
use uuid::Uuid;

use super::{
    ChannelSection, SECTION_MUTED, SIDEBAR_SECTION_EXPAND_STEP, SIDEBAR_SECTION_INITIAL_LIMIT,
    SectionPushOptions, SidebarBuildContext, is_section_collapsed, partition_sidebar_channels,
    push_channel_section,
};
use crate::domain::{ChannelEntry, MutedVisibility, SidebarRow, SidebarSectionTitle};

/// Borrowed state needed to emit collapsible, progressively paginated sidebar sections.
#[derive(Debug)]
pub struct SidebarSectionEmitConfig<'a, S = std::collections::hash_map::RandomState> {
    /// Session visibility of the `Muted` section (`Hidden` omits the section entirely).
    pub muted_visibility: MutedVisibility,
    /// When `true`, bypasses per-section progressive pagination limits.
    pub unread_only: bool,
    /// Per-section visible-row caps.
    pub section_limits: &'a HashMap<String, usize, S>,
    /// Active channel ID, kept visible even past the section limit.
    pub active_channel_id: Option<Uuid>,
    /// Grabbed channel ID during Move/Reorder mode, kept expanded and visible during preview.
    pub pinned_channel_id: Option<Uuid>,
    /// Server-backed channel categories (used to check `collapsed`).
    pub categories: &'a [ChannelCategory],
    /// Ephemeral collapsed section IDs for synthetic fallback sections.
    pub ephemeral_collapsed: &'a HashSet<String, S>,
}

/// Appends `sections` and (when visible) `SECTION_MUTED` into `rows` using collapse and
/// progressive pagination settings from `cfg`.
pub fn push_sidebar_sections<S: BuildHasher>(
    rows: &mut Vec<SidebarRow>,
    sections: Vec<ChannelSection>,
    muted: Vec<ChannelEntry>,
    cfg: &SidebarSectionEmitConfig<'_, S>,
) {
    for section in sections {
        let contains_pinned = cfg
            .pinned_channel_id
            .is_some_and(|id| section.items.iter().any(|e| e.channel.id == id));
        let collapsed = !contains_pinned
            && is_section_collapsed(
                &section.id,
                cfg.muted_visibility,
                cfg.categories,
                cfg.ephemeral_collapsed,
            );
        let mut options = SectionPushOptions::for_section(
            collapsed,
            cfg.unread_only,
            cfg.section_limits,
            &section.id,
            cfg.active_channel_id,
        );
        options.pinned_channel_id = cfg.pinned_channel_id;
        push_channel_section(rows, section, options);
    }
    if cfg.muted_visibility != MutedVisibility::Hidden {
        let collapsed = is_section_collapsed(
            SECTION_MUTED,
            cfg.muted_visibility,
            cfg.categories,
            cfg.ephemeral_collapsed,
        );
        let options = SectionPushOptions::for_section(
            collapsed,
            cfg.unread_only,
            cfg.section_limits,
            SECTION_MUTED,
            cfg.active_channel_id,
        );
        push_channel_section(
            rows,
            ChannelSection {
                id: SECTION_MUTED.to_owned(),
                title: SidebarSectionTitle::Muted,
                items: muted,
                muted: false,
                sorting: CategorySorting::Default,
            },
            options,
        );
    }
}

impl SectionPushOptions {
    /// Builds [`SectionPushOptions`] for `section_id`, bypassing pagination in `unread_only` mode.
    #[must_use]
    pub fn for_section<S: BuildHasher>(
        collapsed: bool,
        unread_only: bool,
        limits: &HashMap<String, usize, S>,
        section_id: &str,
        active_channel_id: Option<Uuid>,
    ) -> Self {
        Self {
            collapsed,
            visible_limit: (!unread_only).then(|| section_visible_limit(limits, section_id)),
            active_channel_id,
            pinned_channel_id: None,
        }
    }
}

/// Returns the current visible-row cap for `section_id`, defaulting to
/// [`SIDEBAR_SECTION_INITIAL_LIMIT`].
#[must_use]
pub fn section_visible_limit<S: BuildHasher>(
    limits: &HashMap<String, usize, S>,
    section_id: &str,
) -> usize {
    limits
        .get(section_id)
        .copied()
        .unwrap_or(SIDEBAR_SECTION_INITIAL_LIMIT)
}

/// Returns `(row_index, channel_id)` pairs for all channel rows currently rendered under
/// `section_id`'s header in `rows`.
#[must_use]
pub fn visible_channel_rows_in_section(
    rows: &[SidebarRow],
    section_id: &str,
) -> Vec<(usize, Uuid)> {
    let Some(header_idx) = rows
        .iter()
        .position(|row| matches!(row, SidebarRow::Header(h) if h.id == section_id))
    else {
        return Vec::new();
    };
    rows[header_idx + 1..]
        .iter()
        .enumerate()
        .take_while(|(_, row)| matches!(row, SidebarRow::Channel(_)))
        .filter_map(|(offset, row)| match row {
            SidebarRow::Channel(entry) => Some((header_idx + 1 + offset, entry.channel.id)),
            _ => None,
        })
        .collect()
}

/// Advances `section_id`'s visible-row limit in `limits` by [`SIDEBAR_SECTION_EXPAND_STEP`].
///
/// The new limit is computed from the maximum of the stored limit and currently visible channel
/// rows, and the function returns the set of channel IDs already visible prior to expansion.
#[must_use]
pub fn bump_section_visible_limit<S: BuildHasher>(
    limits: &mut HashMap<String, usize, S>,
    rows: &[SidebarRow],
    section_id: &str,
) -> HashSet<Uuid> {
    let previously_visible: HashSet<Uuid> = visible_channel_rows_in_section(rows, section_id)
        .into_iter()
        .map(|(_, id)| id)
        .collect();
    let next_limit = section_visible_limit(limits, section_id)
        .max(previously_visible.len())
        .saturating_add(SIDEBAR_SECTION_EXPAND_STEP);
    limits.insert(section_id.to_owned(), next_limit);
    previously_visible
}

/// Returns the row index of the first channel in `section_id` that was not present in
/// `previously_visible` after rebuilding `rows`.
#[must_use]
pub fn first_newly_revealed_row<S: BuildHasher>(
    rows: &[SidebarRow],
    section_id: &str,
    previously_visible: &HashSet<Uuid, S>,
) -> Option<usize> {
    visible_channel_rows_in_section(rows, section_id)
        .into_iter()
        .find(|(_, id)| !previously_visible.contains(id))
        .map(|(pos, _)| pos)
}

/// Returns the minimum visible-row limit required for `channel_id` to appear in `section_id`
/// (its 1-based position within the partitioned section), or `None` if not found.
#[must_use]
pub fn required_section_limit_for_channel(
    section_id: &str,
    channel_id: Uuid,
    ctx: &SidebarBuildContext<'_>,
) -> Option<usize> {
    let (sections, muted) = partition_sidebar_channels(ctx);
    let idx = if section_id == SECTION_MUTED {
        muted.iter().position(|e| e.channel.id == channel_id)
    } else {
        sections
            .iter()
            .find(|s| s.id == section_id)
            .and_then(|s| s.items.iter().position(|e| e.channel.id == channel_id))
    };
    idx.map(|pos| pos.saturating_add(1))
}

/// Raises `section_id`'s stored visible limit in `limits` to at least `min_limit`, returning
/// `true` when the effective limit increased.
pub fn ensure_section_limit<S: BuildHasher>(
    limits: &mut HashMap<String, usize, S>,
    section_id: &str,
    min_limit: usize,
) -> bool {
    if min_limit > section_visible_limit(limits, section_id) {
        limits.insert(section_id.to_owned(), min_limit);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::channel::{Channel, ChannelMember, ChannelUnreadSummary};

    use super::*;
    use crate::{
        domain::{ChannelEntry, SidebarSectionTitle},
        sidebar::{ChannelSection, SECTION_CHANNELS, SectionPushOptions, push_channel_section},
    };

    fn sample_channel(id: u128, name: &str) -> Result<Channel, serde_json::Error> {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(id),
            "team_id": Uuid::from_u128(100),
            "type": "O",
            "display_name": name,
            "name": name.to_lowercase(),
        }))
    }

    fn read_entries(count: usize) -> Result<Vec<ChannelEntry>, serde_json::Error> {
        (1..=count)
            .map(|i| {
                Ok(ChannelEntry {
                    channel: sample_channel(i as u128, &format!("ch-{i:02}"))?,
                    unread: ChannelUnreadSummary::default(),
                    label: format!("ch-{i:02}"),
                    peer_status: None,
                    muted: false,
                })
            })
            .collect()
    }

    #[test]
    fn section_visible_limit_defaults_and_ensure_limit_only_raises() {
        let mut limits = HashMap::new();
        assert_eq!(
            section_visible_limit(&limits, SECTION_CHANNELS),
            SIDEBAR_SECTION_INITIAL_LIMIT
        );
        assert!(!ensure_section_limit(
            &mut limits,
            SECTION_CHANNELS,
            SIDEBAR_SECTION_INITIAL_LIMIT
        ));
        assert!(ensure_section_limit(&mut limits, SECTION_CHANNELS, 22));
        assert_eq!(section_visible_limit(&limits, SECTION_CHANNELS), 22);
        assert!(!ensure_section_limit(&mut limits, SECTION_CHANNELS, 18));
        assert_eq!(section_visible_limit(&limits, SECTION_CHANNELS), 22);
    }

    fn build_section_rows(items: Vec<ChannelEntry>, limit: usize) -> Vec<SidebarRow> {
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
                visible_limit: Some(limit),
                ..SectionPushOptions::default()
            },
        );
        rows
    }

    #[test]
    fn bump_and_first_newly_revealed_row_advance_limit_and_locate_new_item()
    -> Result<(), serde_json::Error> {
        let items = read_entries(25)?;
        let mut limits = HashMap::new();
        let rows = build_section_rows(
            items.clone(),
            section_visible_limit(&limits, SECTION_CHANNELS),
        );

        assert_eq!(
            visible_channel_rows_in_section(&rows, SECTION_CHANNELS).len(),
            SIDEBAR_SECTION_INITIAL_LIMIT
        );
        assert_eq!(
            visible_channel_rows_in_section(&rows, "nonexistent"),
            Vec::new()
        );

        let prev = bump_section_visible_limit(&mut limits, &rows, SECTION_CHANNELS);
        assert_eq!(prev.len(), SIDEBAR_SECTION_INITIAL_LIMIT);
        assert_eq!(
            section_visible_limit(&limits, SECTION_CHANNELS),
            SIDEBAR_SECTION_INITIAL_LIMIT + SIDEBAR_SECTION_EXPAND_STEP
        );

        let expanded_rows =
            build_section_rows(items, section_visible_limit(&limits, SECTION_CHANNELS));
        // Header is at index 0, first 15 channels at 1..=15, first newly revealed channel at 16.
        assert_eq!(
            first_newly_revealed_row(&expanded_rows, SECTION_CHANNELS, &prev),
            Some(1 + SIDEBAR_SECTION_INITIAL_LIMIT)
        );
        Ok(())
    }

    #[test]
    fn required_section_limit_for_channel_covers_regular_and_muted_sections()
    -> Result<(), serde_json::Error> {
        let mut channels = Vec::new();
        for i in 1_u128..=20 {
            channels.push(sample_channel(i, &format!("ch-{i:02}"))?);
        }
        let muted_ch = sample_channel(99, "noisy")?;
        let muted_id = muted_ch.id;
        channels.push(muted_ch);

        let mut members: HashMap<Uuid, ChannelMember> = HashMap::new();
        members.insert(
            muted_id,
            serde_json::from_value(serde_json::json!({
                "channel_id": muted_id,
                "user_id": Uuid::from_u128(1),
                "notify_props": { "mark_unread": "mention" }
            }))?,
        );
        let (users, statuses) = (HashMap::new(), HashMap::new());
        let hidden = crate::sidebar::HiddenConversations::default();
        let ctx = SidebarBuildContext {
            me_id: None,
            channels: &channels,
            members: &members,
            categories: &[],
            category_order: &[],
            users: &users,
            statuses: &statuses,
            show_unread_section: false,
            hidden_conversations: &hidden,
        };

        // ch-18 is at index 17 -> needed limit is 18.
        assert_eq!(
            required_section_limit_for_channel(SECTION_CHANNELS, Uuid::from_u128(18), &ctx),
            Some(18)
        );
        assert_eq!(
            required_section_limit_for_channel(SECTION_MUTED, muted_id, &ctx),
            Some(1)
        );
        assert_eq!(
            required_section_limit_for_channel(SECTION_CHANNELS, Uuid::from_u128(999), &ctx),
            None
        );
        Ok(())
    }

    #[test]
    fn push_sidebar_sections_respects_unread_only_and_muted_visibility()
    -> Result<(), serde_json::Error> {
        let items = read_entries(20)?;
        let muted = read_entries(1)?;
        let (limits, ephemeral) = (HashMap::new(), HashSet::new());
        let run = |entries, muted_items, muted_visibility, unread_only| {
            let mut rows = Vec::new();
            let section = ChannelSection {
                id: SECTION_CHANNELS.to_owned(),
                title: SidebarSectionTitle::Channels,
                items: entries,
                muted: false,
                sorting: CategorySorting::Default,
            };
            let cfg = SidebarSectionEmitConfig {
                muted_visibility,
                unread_only,
                section_limits: &limits,
                active_channel_id: None,
                pinned_channel_id: None,
                categories: &[],
                ephemeral_collapsed: &ephemeral,
            };
            push_sidebar_sections(&mut rows, vec![section], muted_items, &cfg);
            rows
        };

        let rows = run(items.clone(), muted.clone(), MutedVisibility::Hidden, false);
        assert_eq!(
            visible_channel_rows_in_section(&rows, SECTION_CHANNELS).len(),
            SIDEBAR_SECTION_INITIAL_LIMIT
        );
        assert!(
            rows.iter()
                .any(|r| matches!(r, SidebarRow::ShowMore { .. }))
        );
        assert_eq!(
            visible_channel_rows_in_section(&rows, SECTION_MUTED),
            Vec::new()
        );

        let expanded = run(items, muted, MutedVisibility::Expanded, true);
        assert_eq!(
            visible_channel_rows_in_section(&expanded, SECTION_CHANNELS).len(),
            20
        );
        assert_eq!(
            visible_channel_rows_in_section(&expanded, SECTION_MUTED).len(),
            1
        );
        Ok(())
    }
}
