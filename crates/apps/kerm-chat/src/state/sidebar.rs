//! Sidebar grouping, collapsible sections, channel resolution, and selection helpers.

use std::collections::HashMap;

use kerm_chat_api::models::{
    channel::{Channel, ChannelType, ChannelUnreadSummary, compute_channel_unread},
    thread::ThreadSummary,
    user::PresenceState,
};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    AppState, ChannelEntry, MutedVisibility, SidebarMuteTarget, SidebarRow,
    sidebar_sections::{
        CUSTOM_SECTION_PREFIX, ChannelSection, SECTION_MUTED, SECTION_UNREAD_THREADS,
        append_uncategorized_channels, category_section_meta, effective_mention_count,
        merge_or_push_section, push_channel_section, push_threads_section, sort_standard_sections,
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
    /// Returns `true` when `channel_id` exists in the workspace channel list (even if hidden).
    #[must_use]
    pub(crate) fn has_channel_entry(&self, channel_id: Uuid) -> bool {
        self.channel_entries
            .iter()
            .any(|entry| entry.channel.id == channel_id)
    }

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

    /// Returns the mutable channel or custom category currently highlighted in the sidebar.
    #[must_use]
    pub(crate) fn selected_sidebar_mute_target(&self) -> Option<SidebarMuteTarget> {
        match self.sidebar_rows.get(self.selected_row)? {
            SidebarRow::Channel(e) => Some(SidebarMuteTarget::Channel {
                id: e.channel.id,
                muted: e.muted,
            }),
            SidebarRow::Header(h) => {
                let id = h.id.strip_prefix(CUSTOM_SECTION_PREFIX)?;
                let cat = self
                    .categories
                    .iter()
                    .find(|c| c.kind == "custom" && c.id == id)?;
                Some(SidebarMuteTarget::Category {
                    id: cat.id.clone(),
                    muted: cat.muted,
                })
            }
            SidebarRow::Thread(_) | SidebarRow::Spacer => None,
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
        if section_id == SECTION_MUTED && self.muted_visibility == MutedVisibility::Hidden {
            return ChannelSelection {
                selected: false,
                collapsed_sections_to_save: None,
            };
        }
        let saved = self.set_sidebar_section_collapsed(&section_id, false);
        let selected = self
            .sidebar_channel_row(channel_id)
            .inspect(|&pos| self.selected_row = pos)
            .is_some();
        ChannelSelection {
            selected,
            collapsed_sections_to_save: saved,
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
        let (sections, muted) = self.partition_sidebar_channels();

        self.channel_entries = sections
            .iter()
            .flat_map(|section| section.items.iter())
            .chain(muted.iter())
            .cloned()
            .collect();

        let mut rows = Vec::new();
        for section in sections {
            let collapsed = self.is_section_collapsed(&section.id);
            push_channel_section(
                &mut rows,
                &section.id,
                &section.title,
                section.items,
                collapsed,
            );
        }
        push_threads_section(
            &mut rows,
            SECTION_UNREAD_THREADS,
            &t!("sidebar.threads"),
            &self.unread_threads,
            self.is_section_collapsed(SECTION_UNREAD_THREADS),
        );
        if self.muted_visibility != MutedVisibility::Hidden {
            push_channel_section(
                &mut rows,
                SECTION_MUTED,
                &t!("sidebar.muted"),
                muted,
                self.is_section_collapsed(SECTION_MUTED),
            );
        }

        self.sidebar_rows = rows;
        self.restore_selection(prev_channel, prev_header.as_deref());
    }

    fn partition_sidebar_channels(&self) -> (Vec<ChannelSection>, Vec<ChannelEntry>) {
        let muted_cat_ids = self.muted_category_channel_ids();
        let mut muted = Vec::new();
        let mut remaining = HashMap::new();

        for channel in &self.channels {
            let is_muted = self.is_channel_muted(channel.id, &muted_cat_ids);
            let entry = self.build_channel_entry(channel, is_muted);
            if is_muted {
                muted.push(entry);
            } else {
                remaining.insert(channel.id, entry);
            }
        }
        muted.sort_by_key(|entry| {
            (
                std::cmp::Reverse(effective_mention_count(&entry.unread)),
                entry.label.to_lowercase(),
                entry.channel.id,
            )
        });

        let mut sections = self.collect_categorized_sections(&mut remaining);
        append_uncategorized_channels(&mut sections, remaining);
        sort_standard_sections(&mut sections);
        (sections, muted)
    }

    fn collect_categorized_sections(
        &self,
        remaining: &mut HashMap<Uuid, ChannelEntry>,
    ) -> Vec<ChannelSection> {
        let mut sections = Vec::new();
        for cat in self.ordered_categories() {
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

    fn build_channel_entry(&self, channel: &Channel, muted: bool) -> ChannelEntry {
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
            muted,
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
