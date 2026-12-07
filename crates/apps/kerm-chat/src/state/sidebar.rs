//! Sidebar grouping, collapsible sections, channel resolution, and selection helpers.

use std::collections::HashSet;

use kerm_chat_api::models::{
    channel::{Channel, ChannelType, ChannelUnreadSummary, compute_channel_unread},
    thread::ThreadSummary,
    user::PresenceState,
};
use rust_i18n::t;
use uuid::Uuid;

use super::{AppState, ChannelEntry, SidebarHeader, SidebarRow};

/// Stable section identifier for Favorites.
pub(crate) const SECTION_FAVORITES: &str = "favorites";
/// Stable section identifier for Channels.
pub(crate) const SECTION_CHANNELS: &str = "channels";
/// Stable section identifier for Direct Messages.
pub(crate) const SECTION_DIRECT_MESSAGES: &str = "direct_messages";
/// Stable section identifier for Unread Threads.
pub(crate) const SECTION_UNREAD_THREADS: &str = "unread_threads";

impl AppState {
    /// Returns the currently active channel entry, even if its sidebar section is collapsed.
    #[must_use]
    pub(crate) fn active_channel(&self) -> Option<&ChannelEntry> {
        let id = self.active_channel_id?;
        self.channel_entries.iter().find(|e| e.channel.id == id)
    }

    /// Returns the channel UUID currently highlighted in the sidebar.
    #[must_use]
    pub(crate) fn selected_channel_id(&self) -> Option<Uuid> {
        match self.sidebar_rows.get(self.selected_row) {
            Some(SidebarRow::Channel(entry)) => Some(entry.channel.id),
            _ => None,
        }
    }

    /// Returns the unread thread summary currently highlighted in the sidebar, if any.
    #[must_use]
    pub(crate) fn selected_thread_summary(&self) -> Option<&ThreadSummary> {
        match self.sidebar_rows.get(self.selected_row) {
            Some(SidebarRow::Thread(summary)) => Some(summary.as_ref()),
            _ => None,
        }
    }

    /// Returns the section header ID currently highlighted in the sidebar, if any.
    #[must_use]
    pub(crate) fn selected_section_id(&self) -> Option<&str> {
        match self.sidebar_rows.get(self.selected_row) {
            Some(SidebarRow::Header(header)) => Some(header.id.as_str()),
            _ => None,
        }
    }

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

    /// Moves sidebar highlight to the next/previous selectable row (header, channel, or thread).
    pub(crate) fn move_sidebar(&mut self, delta: isize) {
        let indices: Vec<usize> = self
            .sidebar_rows
            .iter()
            .enumerate()
            .filter_map(|(idx, row)| (!matches!(row, SidebarRow::Spacer)).then_some(idx))
            .collect();
        self.step_sidebar_indices(&indices, delta);
    }

    /// Moves sidebar highlight to the next/previous visible channel row (used by `Alt+Up/Down`).
    pub(crate) fn move_sidebar_channel(&mut self, delta: isize) {
        let indices: Vec<usize> = self
            .sidebar_rows
            .iter()
            .enumerate()
            .filter_map(|(idx, row)| matches!(row, SidebarRow::Channel(_)).then_some(idx))
            .collect();
        self.step_sidebar_indices(&indices, delta);
    }

    fn step_sidebar_indices(&mut self, indices: &[usize], delta: isize) {
        if indices.is_empty() {
            return;
        }
        let current_pos = indices
            .iter()
            .position(|&idx| idx == self.selected_row)
            .unwrap_or(0);
        let len = indices.len().cast_signed();
        let next_pos = (current_pos.cast_signed() + delta).rem_euclid(len);
        if let Ok(pos) = usize::try_from(next_pos) {
            self.selected_row = indices[pos];
        }
    }

    /// Moves sidebar highlight to `channel_id`, expanding its section if it is currently collapsed.
    pub(crate) fn select_channel_by_id(&mut self, channel_id: Uuid) -> bool {
        if let Some(pos) = self.sidebar_rows.iter().position(
            |row| matches!(row, SidebarRow::Channel(entry) if entry.channel.id == channel_id),
        ) {
            self.selected_row = pos;
            return true;
        }
        let Some(section_id) = self.section_for_channel(channel_id) else {
            return false;
        };
        if self.collapsed_sections.remove(section_id) {
            self.rebuild_sidebar();
            if let Some(pos) = self.sidebar_rows.iter().position(
                |row| matches!(row, SidebarRow::Channel(entry) if entry.channel.id == channel_id),
            ) {
                self.selected_row = pos;
                return true;
            }
        }
        false
    }

    /// Iterates over all channel entries in the workspace (including those in collapsed sections).
    pub(super) fn sidebar_entries(&self) -> impl Iterator<Item = &ChannelEntry> {
        self.channel_entries.iter()
    }

    /// Rebuilds the grouped, collapsible sidebar rows while preserving highlight stability.
    pub(crate) fn rebuild_sidebar(&mut self) {
        let prev_channel = self.selected_channel_id();
        let prev_header = self.selected_section_id().map(str::to_owned);
        let (favorites, channels, dms) = self.partition_sidebar_channels();

        self.channel_entries = favorites
            .iter()
            .chain(channels.iter())
            .chain(dms.iter())
            .cloned()
            .collect();

        let mut rows = Vec::new();
        push_channel_section(
            &mut rows,
            SECTION_FAVORITES,
            &t!("sidebar.favorites"),
            favorites,
            self.collapsed_sections.contains(SECTION_FAVORITES),
        );
        push_channel_section(
            &mut rows,
            SECTION_CHANNELS,
            &t!("sidebar.channels"),
            channels,
            self.collapsed_sections.contains(SECTION_CHANNELS),
        );
        push_channel_section(
            &mut rows,
            SECTION_DIRECT_MESSAGES,
            &t!("sidebar.direct_messages"),
            dms,
            self.collapsed_sections.contains(SECTION_DIRECT_MESSAGES),
        );
        push_threads_section(
            &mut rows,
            SECTION_UNREAD_THREADS,
            &t!("sidebar.threads"),
            &self.unread_threads,
            self.collapsed_sections.contains(SECTION_UNREAD_THREADS),
        );

        self.sidebar_rows = rows;
        self.restore_selection(prev_channel, prev_header.as_deref());
    }

    fn partition_sidebar_channels(
        &self,
    ) -> (Vec<ChannelEntry>, Vec<ChannelEntry>, Vec<ChannelEntry>) {
        let fav_ids = self.favorite_channel_ids();
        let (mut favorites, mut channels, mut dms) = (Vec::new(), Vec::new(), Vec::new());
        for channel in &self.channels {
            let entry = self.build_channel_entry(channel);
            if fav_ids.contains(&channel.id) {
                favorites.push(entry);
            } else if matches!(channel.kind, ChannelType::Direct | ChannelType::Group) {
                dms.push(entry);
            } else {
                channels.push(entry);
            }
        }
        favorites.sort_by_key(|entry| entry.label.to_lowercase());
        channels.sort_by_key(|entry| entry.label.to_lowercase());
        dms.sort_by_key(|entry| std::cmp::Reverse(entry.channel.last_post_at));
        (favorites, channels, dms)
    }

    fn section_for_channel(&self, channel_id: Uuid) -> Option<&'static str> {
        let channel = self.channels.iter().find(|c| c.id == channel_id)?;
        if self.favorite_channel_ids().contains(&channel_id) {
            Some(SECTION_FAVORITES)
        } else if matches!(channel.kind, ChannelType::Direct | ChannelType::Group) {
            Some(SECTION_DIRECT_MESSAGES)
        } else {
            Some(SECTION_CHANNELS)
        }
    }

    fn sorted_collapsed_sections(&self) -> Vec<String> {
        let mut list: Vec<String> = self.collapsed_sections.iter().cloned().collect();
        list.sort();
        list
    }

    fn favorite_channel_ids(&self) -> HashSet<Uuid> {
        self.categories
            .iter()
            .filter(|cat| cat.kind == "favorites")
            .flat_map(|cat| cat.channel_ids.iter().copied())
            .collect()
    }

    fn build_channel_entry(&self, channel: &Channel) -> ChannelEntry {
        let unread = self
            .members
            .get(&channel.id)
            .map_or_else(ChannelUnreadSummary::default, |member| {
                compute_channel_unread(channel, member)
            });

        let (label, peer_status) = self.resolve_channel_label(channel);
        ChannelEntry {
            channel: channel.clone(),
            unread,
            label,
            peer_status,
        }
    }

    fn resolve_channel_label(&self, channel: &Channel) -> (String, Option<PresenceState>) {
        if channel.kind == ChannelType::Direct
            && let Some(peer_id) = dm_peer_id(&channel.name, self.me.as_ref().map(|m| m.id))
        {
            let name = self
                .users
                .get(&peer_id)
                .map_or_else(|| channel.name.clone(), |u| u.display_label().to_owned());
            let status = self.statuses.get(&peer_id).cloned();
            return (name, status);
        }

        let label = if channel.display_name.trim().is_empty() {
            channel.name.clone()
        } else {
            channel.display_name.clone()
        };
        (label, None)
    }

    fn restore_selection(&mut self, prev_channel: Option<Uuid>, prev_header: Option<&str>) {
        if let Some(header_id) = prev_header
            && let Some(pos) = self
                .sidebar_rows
                .iter()
                .position(|row| matches!(row, SidebarRow::Header(h) if h.id == header_id))
        {
            self.selected_row = pos;
            return;
        }
        if let Some(target) = prev_channel.or(self.active_channel_id)
            && let Some(pos) = self.sidebar_rows.iter().position(
                |row| matches!(row, SidebarRow::Channel(entry) if entry.channel.id == target),
            )
        {
            self.selected_row = pos;
            return;
        }
        if let Some(first) = self
            .sidebar_rows
            .iter()
            .position(|row| matches!(row, SidebarRow::Channel(_)))
            .or_else(|| {
                self.sidebar_rows
                    .iter()
                    .position(|row| matches!(row, SidebarRow::Header(_)))
            })
        {
            self.selected_row = first;
        }
    }
}

fn push_channel_section(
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
    let unread_mentions: u64 = items.iter().map(|e| e.unread.mention_count).sum();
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

fn push_threads_section(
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

/// Extracts the other user's UUID from a kChat DM channel slug (`<uuid_a>__<uuid_b>`).
#[must_use]
pub(crate) fn dm_peer_id(channel_name: &str, me_id: Option<Uuid>) -> Option<Uuid> {
    let (left, right) = channel_name.split_once("__")?;
    let a = Uuid::parse_str(left).ok()?;
    let b = Uuid::parse_str(right).ok()?;
    match me_id {
        Some(me) if a == me => Some(b),
        Some(me) if b == me => Some(a),
        _ => Some(a),
    }
}
