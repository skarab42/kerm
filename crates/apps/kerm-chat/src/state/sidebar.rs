//! Sidebar grouping, collapsible sections, channel resolution, and selection helpers.

use kerm_chat_api::models::{
    channel::{Channel, ChannelType, ChannelUnreadSummary, compute_channel_unread},
    thread::ThreadSummary,
    user::PresenceState,
};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    AppState, ChannelEntry, SidebarRow,
    sidebar_sections::{
        SECTION_CHANNELS, SECTION_DIRECT_MESSAGES, SECTION_FAVORITES, SECTION_UNREAD_THREADS,
        classify_channel_section, push_channel_section, push_threads_section,
    },
};

/// Outcome of [`AppState::select_channel_by_id`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChannelSelection {
    /// Whether the target channel was located and highlighted in the sidebar.
    pub(crate) selected: bool,
    /// Updated sorted collapsed-sections list when a collapsed section was auto-expanded.
    pub(crate) collapsed_sections_to_save: Option<Vec<String>>,
}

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
        let current_pos = indices
            .iter()
            .position(|&idx| idx == self.selected_row)
            .unwrap_or(0);
        if let Some(pos) = kerm_tui::wrap_index(current_pos, delta, indices.len()) {
            self.selected_row = indices[pos];
        }
    }

    /// Moves sidebar highlight to `channel_id`, expanding its section if it is currently collapsed.
    ///
    /// Returns the selection outcome, including the updated sorted collapsed-sections list when a
    /// collapsed section was auto-expanded and needs persistence via `Effect::SaveCollapsedSections`.
    #[must_use]
    pub(crate) fn select_channel_by_id(&mut self, channel_id: Uuid) -> ChannelSelection {
        if let Some(pos) = self.sidebar_channel_row(channel_id) {
            self.selected_row = pos;
            return ChannelSelection {
                selected: true,
                collapsed_sections_to_save: None,
            };
        }
        let Some(section_id) = self.section_for_channel(channel_id) else {
            return ChannelSelection {
                selected: false,
                collapsed_sections_to_save: None,
            };
        };
        let Some(saved) = self.set_sidebar_section_collapsed(section_id, false) else {
            return ChannelSelection {
                selected: false,
                collapsed_sections_to_save: None,
            };
        };
        let selected = self
            .sidebar_channel_row(channel_id)
            .inspect(|&pos| self.selected_row = pos)
            .is_some();
        ChannelSelection {
            selected,
            collapsed_sections_to_save: Some(saved),
        }
    }

    fn sidebar_channel_row(&self, channel_id: Uuid) -> Option<usize> {
        self.sidebar_rows.iter().position(
            |row| matches!(row, SidebarRow::Channel(entry) if entry.channel.id == channel_id),
        )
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
            match classify_channel_section(channel, &fav_ids) {
                SECTION_FAVORITES => favorites.push(entry),
                SECTION_DIRECT_MESSAGES => dms.push(entry),
                _ => channels.push(entry),
            }
        }
        favorites.sort_by_key(|entry| entry.label.to_lowercase());
        channels.sort_by_key(|entry| entry.label.to_lowercase());
        dms.sort_by_key(|entry| std::cmp::Reverse(entry.channel.last_post_at));
        (favorites, channels, dms)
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
