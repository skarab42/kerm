//! Collapsible sidebar section helpers and unread-thread row builders on [`AppState`].

use std::collections::HashSet;

use kerm_chat_api::models::{
    channel::{Channel, ChannelType, ChannelUnreadSummary},
    thread::ThreadSummary,
};
use uuid::Uuid;

use super::{AppState, ChannelEntry, SidebarHeader, SidebarRow};

/// Stable section identifier for Favorites.
pub(super) const SECTION_FAVORITES: &str = "favorites";
/// Stable section identifier for Channels.
pub(super) const SECTION_CHANNELS: &str = "channels";
/// Stable section identifier for Direct Messages.
pub(super) const SECTION_DIRECT_MESSAGES: &str = "direct_messages";
/// Stable section identifier for Unread Threads.
pub(super) const SECTION_UNREAD_THREADS: &str = "unread_threads";

impl AppState {
    /// Removes `thread_id` from the unread threads list and refreshes the sidebar if present.
    pub(crate) fn mark_unread_thread_read(&mut self, thread_id: Uuid) {
        let before = self.unread_threads.len();
        self.unread_threads.retain(|t| t.id != thread_id);
        if self.unread_threads.len() != before {
            self.rebuild_sidebar();
        }
    }

    /// Toggles collapse state for `section_id`, rebuilds the sidebar, and returns the sorted list
    /// of collapsed section IDs for config persistence.
    pub(crate) fn toggle_sidebar_section(&mut self, section_id: &str) -> Vec<String> {
        let now_collapsed = !self.collapsed_sections.contains(section_id);
        self.set_sidebar_section_collapsed(section_id, now_collapsed);
        self.sorted_collapsed_sections()
    }

    /// Sets collapse state for `section_id`, returning the sorted collapsed list if it changed.
    pub(crate) fn set_sidebar_section_collapsed(
        &mut self,
        section_id: &str,
        collapsed: bool,
    ) -> Option<Vec<String>> {
        let changed = if collapsed {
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
        Some(self.sorted_collapsed_sections())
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

    pub(super) fn section_for_channel(&self, channel_id: Uuid) -> Option<&'static str> {
        let channel = self.channels.iter().find(|c| c.id == channel_id)?;
        Some(classify_channel_section(
            channel,
            &self.favorite_channel_ids(),
        ))
    }

    pub(super) fn favorite_channel_ids(&self) -> HashSet<Uuid> {
        self.categories
            .iter()
            .filter(|cat| cat.kind == "favorites")
            .flat_map(|cat| cat.channel_ids.iter().copied())
            .collect()
    }

    fn sorted_collapsed_sections(&self) -> Vec<String> {
        let mut list: Vec<String> = self.collapsed_sections.iter().cloned().collect();
        list.sort();
        list
    }
}

/// Classifies a channel into its canonical sidebar section identifier.
#[must_use]
pub(super) fn classify_channel_section(channel: &Channel, fav_ids: &HashSet<Uuid>) -> &'static str {
    if fav_ids.contains(&channel.id) {
        SECTION_FAVORITES
    } else if matches!(channel.kind, ChannelType::Direct | ChannelType::Group) {
        SECTION_DIRECT_MESSAGES
    } else {
        SECTION_CHANNELS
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
    let unread_count = items.iter().filter(|e| e.unread.has_unread).count();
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
    use super::*;

    fn sample_channel(id: &str, kind: &str) -> Result<Channel, serde_json::Error> {
        serde_json::from_str(&format!(
            r#"{{"id":"{id}","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"{kind}","display_name":"Test","name":"test"}}"#
        ))
    }

    #[test]
    fn classify_channel_section_applies_priority_order() -> Result<(), serde_json::Error> {
        let open = sample_channel("550e8400-e29b-41d4-a716-446655440001", "O")?;
        let direct = sample_channel("550e8400-e29b-41d4-a716-446655440002", "D")?;
        let group = sample_channel("550e8400-e29b-41d4-a716-446655440003", "G")?;
        let empty = HashSet::new();

        assert_eq!(classify_channel_section(&open, &empty), SECTION_CHANNELS);
        assert_eq!(
            classify_channel_section(&direct, &empty),
            SECTION_DIRECT_MESSAGES
        );
        assert_eq!(
            classify_channel_section(&group, &empty),
            SECTION_DIRECT_MESSAGES
        );

        let favs = HashSet::from([open.id, direct.id, group.id]);
        assert_eq!(classify_channel_section(&open, &favs), SECTION_FAVORITES);
        assert_eq!(classify_channel_section(&direct, &favs), SECTION_FAVORITES);
        assert_eq!(classify_channel_section(&group, &favs), SECTION_FAVORITES);
        Ok(())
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
}
