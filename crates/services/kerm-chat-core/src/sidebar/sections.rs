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
    ChannelEntry, SidebarHeader, SidebarRow, SidebarSectionTitle, effective_mention_count,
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
pub fn push_channel_section(rows: &mut Vec<SidebarRow>, section: ChannelSection, collapsed: bool) {
    if section.items.is_empty() {
        return;
    }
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
    rows.push(SidebarRow::Header(SidebarHeader {
        id: section.id,
        title: section.title,
        collapsed,
        muted: section.muted,
        item_count: section.items.len(),
        unread_mentions,
        unread_count,
    }));
    if !collapsed {
        rows.extend(
            section
                .items
                .into_iter()
                .map(|entry| SidebarRow::Channel(Box::new(entry))),
        );
    }
}
