//! Collapsible sidebar section helpers and unread-thread row builders on [`AppState`].

use std::collections::{HashMap, HashSet};

use kerm_chat_api::models::{
    channel::{ChannelCategory, ChannelMember, ChannelType, ChannelUnreadSummary},
    thread::ThreadSummary,
};
use rust_i18n::t;
use uuid::Uuid;

use super::{AppState, ChannelEntry, MutedVisibility, SidebarHeader, SidebarRow};
use crate::format::sanitize_terminal_text;

/// Stable section identifier for Favorites.
pub(super) const SECTION_FAVORITES: &str = "favorites";
/// Stable section identifier for Channels.
pub(super) const SECTION_CHANNELS: &str = "channels";
/// Stable section identifier for Direct Messages.
pub(super) const SECTION_DIRECT_MESSAGES: &str = "direct_messages";
/// Stable section identifier for Unread Threads.
pub(super) const SECTION_UNREAD_THREADS: &str = "unread_threads";
/// Stable section identifier for Muted channels.
pub(super) const SECTION_MUTED: &str = "muted";

/// Ordered channel group ready to be emitted into sidebar rows.
pub(super) struct ChannelSection {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) items: Vec<ChannelEntry>,
}

/// Prefix for custom user category sidebar section IDs (`"cat:<category_id>"`).
pub(super) const CUSTOM_SECTION_PREFIX: &str = "cat:";

/// Returns the stable sidebar section ID for a custom user category.
#[must_use]
pub(super) fn custom_section_id(cat_id: &str) -> String {
    format!("{CUSTOM_SECTION_PREFIX}{cat_id}")
}

/// Sanitizes and normalizes a custom category's display title, falling back to `fallback_id`.
#[must_use]
pub(super) fn custom_category_title(display_name: &str, fallback_id: &str) -> String {
    let clean = sanitize_terminal_text(display_name).trim().to_uppercase();
    if clean.is_empty() {
        sanitize_terminal_text(fallback_id).trim().to_uppercase()
    } else {
        clean
    }
}

/// Maps a [`ChannelCategory`] to its `(section_id, display_title)` pair when supported.
#[must_use]
pub(super) fn category_section_meta(cat: &ChannelCategory) -> Option<(String, String)> {
    match cat.kind.as_str() {
        "favorites" => Some((
            SECTION_FAVORITES.to_owned(),
            t!("sidebar.favorites").into_owned(),
        )),
        "custom" => Some((
            custom_section_id(&cat.id),
            custom_category_title(&cat.display_name, &cat.id),
        )),
        "channels" => Some((
            SECTION_CHANNELS.to_owned(),
            t!("sidebar.channels").into_owned(),
        )),
        "direct_messages" => Some((
            SECTION_DIRECT_MESSAGES.to_owned(),
            t!("sidebar.direct_messages").into_owned(),
        )),
        _ => None,
    }
}

/// Merges `items` into an existing section with matching `id`, or appends a new section.
pub(super) fn merge_or_push_section(
    sections: &mut Vec<ChannelSection>,
    id: &str,
    title: String,
    items: Vec<ChannelEntry>,
) {
    if let Some(existing) = sections.iter_mut().find(|section| section.id == id) {
        existing.items.extend(items);
    } else {
        sections.push(ChannelSection {
            id: id.to_owned(),
            title,
            items,
        });
    }
}

pub(super) fn append_uncategorized_channels(
    sections: &mut Vec<ChannelSection>,
    remaining: HashMap<Uuid, ChannelEntry>,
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
        let title = t!("sidebar.channels").into_owned();
        merge_or_push_section(sections, SECTION_CHANNELS, title, extra_channels);
    }
    if !extra_dms.is_empty() {
        let title = t!("sidebar.direct_messages").into_owned();
        merge_or_push_section(sections, SECTION_DIRECT_MESSAGES, title, extra_dms);
    }
}

pub(super) fn sort_standard_sections(sections: &mut [ChannelSection]) {
    for section in sections {
        match section.id.as_str() {
            SECTION_CHANNELS => section
                .items
                .sort_by_key(|e| (e.label.to_lowercase(), e.channel.id)),
            SECTION_DIRECT_MESSAGES => section.items.sort_by_key(|e| {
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

impl AppState {
    /// Removes `thread_id` from the unread threads list and refreshes the sidebar if present.
    pub(crate) fn mark_unread_thread_read(&mut self, thread_id: Uuid) {
        let before = self.unread_threads.len();
        self.unread_threads.retain(|t| t.id != thread_id);
        if self.unread_threads.len() != before {
            self.rebuild_sidebar();
        }
    }

    /// Returns `true` when `section_id` is currently collapsed (`MUTED` starts collapsed by default).
    #[must_use]
    pub(super) fn is_section_collapsed(&self, section_id: &str) -> bool {
        if section_id == SECTION_MUTED {
            self.muted_visibility != MutedVisibility::Expanded
        } else {
            self.collapsed_sections.contains(section_id)
        }
    }

    /// Toggles collapse state for `section_id`, returning the sorted persisted collapsed list
    /// when `collapsed_sections` changed (`None` for session-only `MUTED`).
    pub(crate) fn toggle_sidebar_section(&mut self, section_id: &str) -> Option<Vec<String>> {
        let now_collapsed = !self.is_section_collapsed(section_id);
        self.set_sidebar_section_collapsed(section_id, now_collapsed)
    }

    /// Sets collapse state for `section_id`, returning the sorted persisted collapsed list when
    /// `collapsed_sections` changed (`None` for no-ops and session-only `MUTED`).
    pub(crate) fn set_sidebar_section_collapsed(
        &mut self,
        section_id: &str,
        collapsed: bool,
    ) -> Option<Vec<String>> {
        let is_muted = section_id == SECTION_MUTED;
        let changed = if is_muted {
            self.muted_visibility.set_collapsed(collapsed)
        } else if collapsed {
            self.collapsed_sections.insert(section_id.to_owned())
        } else {
            self.collapsed_sections.remove(section_id)
        };
        if !changed {
            return None;
        }
        self.rebuild_sidebar();
        if let Some(pos) = self
            .sidebar_rows
            .iter()
            .position(|row| matches!(row, SidebarRow::Header(h) if h.id == section_id))
        {
            self.selected_row = pos;
        }
        (!is_muted).then(|| self.sorted_collapsed_sections())
    }

    /// Moves sidebar highlight up to the parent section header of the current item, if any.
    pub(crate) fn select_parent_sidebar_header(&mut self) {
        for idx in (0..self.selected_row).rev() {
            if matches!(self.sidebar_rows.get(idx), Some(SidebarRow::Header(_))) {
                self.selected_row = idx;
                return;
            }
        }
    }

    /// Returns the sidebar section ID that owns `channel_id`, matching [`AppState::rebuild_sidebar`].
    #[must_use]
    pub(super) fn section_for_channel(&self, channel_id: Uuid) -> Option<String> {
        let channel = self.channels.iter().find(|c| c.id == channel_id)?;
        let muted_cat_ids = self.muted_category_channel_ids();
        if self.is_channel_muted(channel_id, &muted_cat_ids) {
            return Some(SECTION_MUTED.to_owned());
        }
        for cat in self.ordered_categories() {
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

    /// Returns workspace categories ordered by `category_order`, appending any unlisted categories.
    #[must_use]
    pub(super) fn ordered_categories(&self) -> Vec<&ChannelCategory> {
        let mut seen = HashSet::with_capacity(self.categories.len());
        let mut ordered = Vec::with_capacity(self.categories.len());
        for id in &self.category_order {
            if let Some(cat) = self.categories.iter().find(|c| c.id == *id)
                && seen.insert(cat.id.as_str())
            {
                ordered.push(cat);
            }
        }
        for cat in &self.categories {
            if seen.insert(cat.id.as_str()) {
                ordered.push(cat);
            }
        }
        ordered
    }

    #[must_use]
    pub(super) fn muted_category_channel_ids(&self) -> HashSet<Uuid> {
        self.categories
            .iter()
            .filter(|cat| cat.muted)
            .flat_map(|cat| cat.channel_ids.iter().copied())
            .collect()
    }

    #[must_use]
    pub(super) fn is_channel_muted(&self, channel_id: Uuid, muted_cat_ids: &HashSet<Uuid>) -> bool {
        muted_cat_ids.contains(&channel_id)
            || self
                .members
                .get(&channel_id)
                .is_some_and(ChannelMember::is_muted)
    }

    fn sorted_collapsed_sections(&self) -> Vec<String> {
        let mut list: Vec<String> = self.collapsed_sections.iter().cloned().collect();
        list.sort();
        list
    }
}

/// Returns the effective unread mention count for a channel across CRT root, legacy, and urgent counters.
#[must_use]
pub(crate) fn effective_mention_count(unread: &ChannelUnreadSummary) -> u64 {
    unread
        .mention_root_count
        .max(unread.mention_count)
        .max(unread.urgent_mention_count)
}

pub(super) fn push_channel_section(
    rows: &mut Vec<SidebarRow>,
    id: &str,
    title: &str,
    items: Vec<ChannelEntry>,
    collapsed: bool,
) {
    if items.is_empty() {
        return;
    }
    if !rows.is_empty() {
        rows.push(SidebarRow::Spacer);
    }
    let unread_mentions: u64 = items
        .iter()
        .map(|e| effective_mention_count(&e.unread))
        .sum();
    let unread_count = items
        .iter()
        .filter(|e| !e.muted && e.unread.has_unread)
        .count();
    rows.push(SidebarRow::Header(SidebarHeader {
        id: id.to_owned(),
        title: title.to_owned(),
        collapsed,
        item_count: items.len(),
        unread_mentions,
        unread_count,
    }));
    if !collapsed {
        rows.extend(
            items
                .into_iter()
                .map(|entry| SidebarRow::Channel(Box::new(entry))),
        );
    }
}

pub(super) fn push_threads_section(
    rows: &mut Vec<SidebarRow>,
    id: &str,
    title: &str,
    items: &[ThreadSummary],
    collapsed: bool,
) {
    if items.is_empty() {
        return;
    }
    if !rows.is_empty() {
        rows.push(SidebarRow::Spacer);
    }
    let unread_mentions: u64 = items.iter().map(|t| t.unread_mentions).sum();
    rows.push(SidebarRow::Header(SidebarHeader {
        id: id.to_owned(),
        title: title.to_owned(),
        collapsed,
        item_count: items.len(),
        unread_mentions,
        unread_count: items.len(),
    }));
    if !collapsed {
        let mut sorted: Vec<ThreadSummary> = items.to_vec();
        sorted.sort_by_key(|t| std::cmp::Reverse(t.last_reply_at));
        rows.extend(
            sorted
                .into_iter()
                .map(|summary| SidebarRow::Thread(Box::new(summary))),
        );
    }
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::channel::Channel;

    use super::*;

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
        push_channel_section(&mut rows, SECTION_CHANNELS, "CHANNELS", vec![entry], true);
        assert_eq!(rows.len(), 1);
        assert!(matches!(
            &rows[0],
            SidebarRow::Header(header) if header.collapsed && header.unread_mentions == 2
        ));
        Ok(())
    }

    #[test]
    fn collapsed_muted_section_suppresses_plain_unreads_but_keeps_mentions()
    -> Result<(), serde_json::Error> {
        let ch1: Channel = serde_json::from_str(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"Noisy","name":"noisy"}"#,
        )?;
        let ch2: Channel = serde_json::from_str(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440002","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"Alerts","name":"alerts"}"#,
        )?;
        let entries = vec![
            ChannelEntry {
                channel: ch1,
                unread: ChannelUnreadSummary {
                    has_unread: true,
                    unread_count: 5,
                    unread_root_count: 5,
                    mention_count: 0,
                    mention_root_count: 0,
                    urgent_mention_count: 0,
                },
                label: "Noisy".to_owned(),
                peer_status: None,
                muted: true,
            },
            ChannelEntry {
                channel: ch2,
                unread: ChannelUnreadSummary {
                    has_unread: true,
                    unread_count: 3,
                    unread_root_count: 3,
                    mention_count: 1,
                    mention_root_count: 1,
                    urgent_mention_count: 0,
                },
                label: "Alerts".to_owned(),
                peer_status: None,
                muted: true,
            },
        ];
        let mut rows = Vec::new();
        push_channel_section(&mut rows, SECTION_MUTED, "MUTED", entries, true);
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
