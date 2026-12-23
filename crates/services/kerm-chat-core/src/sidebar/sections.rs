//! Sidebar section metadata, ordering, merging, sorting, and row emission helpers.

use std::{
    collections::{HashMap, HashSet},
    hash::BuildHasher,
};

use kerm_app::sanitize_display_text;
use kerm_chat_api::models::channel::{ChannelCategory, ChannelType};
use uuid::Uuid;

use super::is_channel_entry_unread;
use crate::domain::{
    ChannelEntry, MutedVisibility, SidebarHeader, SidebarRow, SidebarSectionTitle,
    effective_mention_count,
};

/// Stable section identifier for Favorites.
pub const SECTION_FAVORITES: &str = "favorites";
/// Stable section identifier for Channels.
pub const SECTION_CHANNELS: &str = "channels";
/// Stable section identifier for Direct Messages.
pub const SECTION_DIRECT_MESSAGES: &str = "direct_messages";
/// Stable section identifier for Muted channels.
pub const SECTION_MUTED: &str = "muted";
/// Prefix for custom user category sidebar section IDs (`"cat:<category_id>"`).
pub const CUSTOM_SECTION_PREFIX: &str = "cat:";
/// Default maximum number of channel rows initially shown per expanded sidebar section.
pub const SIDEBAR_SECTION_INITIAL_LIMIT: usize = 15;
/// Number of additional channel rows revealed each time a section's `Show more` row is activated.
pub const SIDEBAR_SECTION_EXPAND_STEP: usize = 20;

/// Display options controlling section collapse and progressive pagination.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SectionPushOptions {
    /// Whether the section header is currently collapsed.
    pub collapsed: bool,
    /// Optional maximum number of read/inactive rows initially shown (`None` disables pagination).
    pub visible_limit: Option<usize>,
    /// Active channel ID, which is always kept visible even past `visible_limit`.
    pub active_channel_id: Option<Uuid>,
}

/// Ordered channel group ready to be emitted into sidebar rows.
#[derive(Debug, Clone)]
pub struct ChannelSection {
    /// Stable section identifier (e.g. `"channels"`, `"cat:<id>"`).
    pub id: String,
    /// Locale-agnostic section title.
    pub title: SidebarSectionTitle,
    /// Ordered channels belonging to this section.
    pub items: Vec<ChannelEntry>,
    /// Whether this section represents a muted custom category.
    pub muted: bool,
}

/// Returns the stable sidebar section ID for a custom user category.
#[must_use]
pub fn custom_section_id(cat_id: &str) -> String {
    format!("{CUSTOM_SECTION_PREFIX}{cat_id}")
}

/// Sanitizes and normalizes a custom category's display title, falling back to `fallback_id`.
#[must_use]
pub fn custom_category_title(display_name: &str, fallback_id: &str) -> String {
    let clean = sanitize_display_text(display_name).trim().to_uppercase();
    if clean.is_empty() {
        sanitize_display_text(fallback_id).trim().to_uppercase()
    } else {
        clean
    }
}

/// Maps a [`ChannelCategory`] to its `(section_id, section_title)` pair when supported.
#[must_use]
pub fn category_section_meta(cat: &ChannelCategory) -> Option<(String, SidebarSectionTitle)> {
    match cat.kind.as_str() {
        "favorites" => Some((SECTION_FAVORITES.to_owned(), SidebarSectionTitle::Favorites)),
        "custom" => Some((
            custom_section_id(&cat.id),
            SidebarSectionTitle::Custom(custom_category_title(&cat.display_name, &cat.id)),
        )),
        "channels" => Some((SECTION_CHANNELS.to_owned(), SidebarSectionTitle::Channels)),
        "direct_messages" => Some((
            SECTION_DIRECT_MESSAGES.to_owned(),
            SidebarSectionTitle::DirectMessages,
        )),
        _ => None,
    }
}

/// Returns `true` when `cat` corresponds to the given sidebar `section_id`.
#[must_use]
pub fn category_matches_section_id(cat: &ChannelCategory, section_id: &str) -> bool {
    match cat.kind.as_str() {
        "favorites" => section_id == SECTION_FAVORITES,
        "channels" => section_id == SECTION_CHANNELS,
        "direct_messages" => section_id == SECTION_DIRECT_MESSAGES,
        "custom" => section_id
            .strip_prefix(CUSTOM_SECTION_PREFIX)
            .is_some_and(|id| id == cat.id),
        _ => false,
    }
}

/// Returns `true` when `section_id` is currently collapsed.
///
/// Consults `muted_visibility` for `SECTION_MUTED`, `ChannelCategory::collapsed` for
/// server-backed categories, and `ephemeral_collapsed` for synthetic fallback sections.
#[must_use]
pub fn is_section_collapsed<S: BuildHasher>(
    section_id: &str,
    muted_visibility: MutedVisibility,
    categories: &[ChannelCategory],
    ephemeral_collapsed: &HashSet<String, S>,
) -> bool {
    if section_id == SECTION_MUTED {
        return muted_visibility != MutedVisibility::Expanded;
    }
    if let Some(cat) = categories
        .iter()
        .find(|cat| category_matches_section_id(cat, section_id))
    {
        return cat.collapsed;
    }
    ephemeral_collapsed.contains(section_id)
}

/// Returns workspace categories ordered by `category_order`, appending any unlisted categories.
#[must_use]
pub fn ordered_categories<'a>(
    categories: &'a [ChannelCategory],
    category_order: &[String],
) -> Vec<&'a ChannelCategory> {
    let mut seen = HashSet::with_capacity(categories.len());
    let mut ordered = Vec::with_capacity(categories.len());
    for id in category_order {
        if let Some(cat) = categories.iter().find(|c| c.id == *id)
            && seen.insert(cat.id.as_str())
        {
            ordered.push(cat);
        }
    }
    for cat in categories {
        if seen.insert(cat.id.as_str()) {
            ordered.push(cat);
        }
    }
    ordered
}

/// Merges `section` into an existing section with matching `id`, or appends it.
pub fn merge_or_push_section(sections: &mut Vec<ChannelSection>, section: ChannelSection) {
    if let Some(existing) = sections.iter_mut().find(|s| s.id == section.id) {
        existing.items.extend(section.items);
        existing.muted |= section.muted;
    } else {
        sections.push(section);
    }
}

/// Appends uncategorized channels into the standard `channels` and `direct_messages` sections.
pub fn append_uncategorized_channels<S: BuildHasher>(
    sections: &mut Vec<ChannelSection>,
    remaining: HashMap<Uuid, ChannelEntry, S>,
) {
    let (mut extra_channels, mut extra_dms) = (Vec::new(), Vec::new());
    for entry in remaining.into_values() {
        if matches!(entry.channel.kind, ChannelType::Direct | ChannelType::Group) {
            extra_dms.push(entry);
        } else {
            extra_channels.push(entry);
        }
    }
    if !extra_channels.is_empty() {
        merge_or_push_section(
            sections,
            ChannelSection {
                id: SECTION_CHANNELS.to_owned(),
                title: SidebarSectionTitle::Channels,
                items: extra_channels,
                muted: false,
            },
        );
    }
    if !extra_dms.is_empty() {
        merge_or_push_section(
            sections,
            ChannelSection {
                id: SECTION_DIRECT_MESSAGES.to_owned(),
                title: SidebarSectionTitle::DirectMessages,
                items: extra_dms,
                muted: false,
            },
        );
    }
}

/// Sorts standard `channels` alphabetically and `direct_messages` by recency (then alphabetically).
pub fn sort_standard_sections(sections: &mut [ChannelSection]) {
    for section in sections {
        match section.id.as_str() {
            SECTION_CHANNELS => section
                .items
                .sort_by_cached_key(|e| (e.label.to_lowercase(), e.channel.id)),
            SECTION_DIRECT_MESSAGES => section.items.sort_by_cached_key(|e| {
                (
                    std::cmp::Reverse(e.channel.last_post_at),
                    e.label.to_lowercase(),
                    e.channel.id,
                )
            }),
            _ => {}
        }
    }
}

/// Filters sidebar sections and muted channels to unread entries plus the active channel anchor.
///
/// Retains entries matching [`is_channel_entry_unread`] or whose channel ID equals
/// `active_channel_id`, and drops sections whose `items` become empty.
#[must_use]
pub fn filter_unread_sections(
    sections: Vec<ChannelSection>,
    muted: Vec<ChannelEntry>,
    active_channel_id: Option<Uuid>,
) -> (Vec<ChannelSection>, Vec<ChannelEntry>) {
    let keep = |entry: &ChannelEntry| {
        is_channel_entry_unread(entry) || Some(entry.channel.id) == active_channel_id
    };
    let filtered_sections = sections
        .into_iter()
        .filter_map(|mut section| {
            section.items.retain(keep);
            (!section.items.is_empty()).then_some(section)
        })
        .collect();
    let filtered_muted = muted.into_iter().filter(keep).collect();
    (filtered_sections, filtered_muted)
}

/// Appends a collapsible channel section header and (when expanded) its channel rows to `rows`.
///
/// Header totals (`item_count`, `unread_mentions`, `unread_count`) always reflect the full
/// `section.items` list. When expanded with `options.visible_limit` set and
/// `section.items.len() > limit`, items at `idx < limit`, unread/mentioned entries, and the
/// active channel are emitted in section order, followed by a [`SidebarRow::ShowMore`] row when
/// any items remain hidden.
pub fn push_channel_section(
    rows: &mut Vec<SidebarRow>,
    section: ChannelSection,
    options: SectionPushOptions,
) {
    if section.items.is_empty() {
        return;
    }
    let total_items = section.items.len();
    let unread_mentions: u64 = section
        .items
        .iter()
        .map(|e| effective_mention_count(&e.unread))
        .sum();
    let unread_count = section
        .items
        .iter()
        .filter(|e| !e.muted && e.unread.has_unread)
        .count();
    let section_id = section.id;
    rows.push(SidebarRow::Header(SidebarHeader {
        id: section_id.clone(),
        title: section.title,
        collapsed: options.collapsed,
        muted: section.muted,
        item_count: total_items,
        unread_mentions,
        unread_count,
    }));
    if options.collapsed {
        return;
    }
    let limit = options.visible_limit.filter(|&lim| total_items > lim);
    let mut emitted = 0_usize;
    for (idx, entry) in section.items.into_iter().enumerate() {
        let keep = limit.is_none_or(|lim| {
            idx < lim
                || is_channel_entry_unread(&entry)
                || Some(entry.channel.id) == options.active_channel_id
        });
        if keep {
            rows.push(SidebarRow::Channel(Box::new(entry)));
            emitted += 1;
        }
    }
    let remaining = total_items.saturating_sub(emitted);
    if remaining > 0 {
        rows.push(SidebarRow::ShowMore {
            section_id,
            remaining,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use kerm_chat_api::models::channel::ChannelCategory;

    use super::{
        SECTION_CHANNELS, SECTION_FAVORITES, SECTION_MUTED, custom_section_id, is_section_collapsed,
    };
    use crate::domain::MutedVisibility;

    #[test]
    fn is_section_collapsed_checks_muted_categories_and_ephemeral_fallback()
    -> Result<(), serde_json::Error> {
        let categories: Vec<ChannelCategory> = serde_json::from_value(serde_json::json!([
            {"id": "fav-cat-id", "type": "favorites", "display_name": "Favorites", "collapsed": true, "channel_ids": []},
            {"id": "custom-1", "type": "custom", "display_name": "Custom", "collapsed": false, "channel_ids": []}
        ]))?;
        let ephemeral = HashSet::from([SECTION_CHANNELS.to_owned()]);
        let check = |id: &str, vis| is_section_collapsed(id, vis, &categories, &ephemeral);

        assert!(check(SECTION_MUTED, MutedVisibility::Hidden));
        assert!(check(SECTION_MUTED, MutedVisibility::Collapsed));
        assert!(!check(SECTION_MUTED, MutedVisibility::Expanded));

        assert!(check(SECTION_FAVORITES, MutedVisibility::Expanded));
        assert!(!check(
            &custom_section_id("custom-1"),
            MutedVisibility::Expanded
        ));

        assert!(check(SECTION_CHANNELS, MutedVisibility::Expanded));
        assert!(!check("unknown-section", MutedVisibility::Expanded));
        Ok(())
    }
}
