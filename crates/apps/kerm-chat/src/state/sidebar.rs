//! Sidebar grouping, collapsible sections, channel resolution, and selection helpers.

use kerm_chat_core::sidebar::{
    SECTION_MUTED, SidebarMoveSession, SidebarMoveTarget, SidebarSectionEmitConfig,
    filter_unread_sections, partition_sidebar_channels, push_sidebar_sections,
    selected_sidebar_mute_target,
};
use uuid::Uuid;

use super::{
    AppState, ChannelEntry, MutedVisibility, SidebarMuteTarget, SidebarRow,
    drafts::resolve_sidebar_selection, sidebar_sections::CategoryCollapseChange,
};

/// Outcome of [`AppState::select_channel_by_id`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChannelSelection {
    /// Whether the target channel was located and highlighted in the sidebar.
    pub(crate) selected: bool,
    /// Server-backed category that was auto-expanded and should be synced to kChat.
    pub(crate) expanded_category: Option<CategoryCollapseChange>,
}

impl AppState {
    /// Returns `true` when `channel_id` exists in the workspace channel list (even if hidden).
    #[must_use]
    pub(crate) fn has_channel_entry(&self, channel_id: Uuid) -> bool {
        self.channel_entries
            .iter()
            .any(|entry| entry.channel.id == channel_id)
    }

    /// Returns the currently active joined channel entry, even if its sidebar section is collapsed.
    #[must_use]
    pub(crate) fn active_channel_entry(&self) -> Option<&ChannelEntry> {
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

    /// Returns `true` when the pinned `Threads` view entry is highlighted in the sidebar.
    #[must_use]
    pub(crate) fn is_threads_view_selected(&self) -> bool {
        matches!(
            self.sidebar_rows.get(self.selected_row),
            Some(SidebarRow::ThreadsView)
        )
    }

    /// Moves sidebar highlight to the pinned `Threads` view row if present.
    pub(crate) fn select_threads_view_row(&mut self) {
        self.select_sidebar_row_where(|row| matches!(row, SidebarRow::ThreadsView));
    }

    /// Moves sidebar highlight to the section header row with `section_id`, if present.
    pub(crate) fn select_sidebar_section_header(&mut self, section_id: &str) {
        self.select_sidebar_row_where(
            |row| matches!(row, SidebarRow::Header(header) if header.id == section_id),
        );
    }

    /// Moves sidebar highlight to the first row matching `pred`, if any.
    pub(super) fn select_sidebar_row_where(&mut self, pred: impl Fn(&SidebarRow) -> bool) {
        if let Some(pos) = self.sidebar_rows.iter().position(pred) {
            self.selected_row = pos;
        }
    }

    /// Returns the section header ID currently highlighted in the sidebar, if any.
    #[must_use]
    pub(crate) fn selected_section_id(&self) -> Option<&str> {
        self.selected_sidebar_section(false)
    }

    /// Returns the section ID owned by the currently highlighted `Show more` row, if any.
    #[must_use]
    pub(crate) fn selected_show_more_section_id(&self) -> Option<&str> {
        self.selected_sidebar_section(true)
    }

    fn selected_sidebar_section(&self, show_more: bool) -> Option<&str> {
        match (show_more, self.sidebar_rows.get(self.selected_row)?) {
            (false, SidebarRow::Header(header)) => Some(header.id.as_str()),
            (true, SidebarRow::ShowMore { section_id, .. }) => Some(section_id.as_str()),
            _ => None,
        }
    }

    /// Returns the mutable channel or custom category currently highlighted in the sidebar.
    #[must_use]
    pub(crate) fn selected_sidebar_mute_target(&self) -> Option<SidebarMuteTarget> {
        selected_sidebar_mute_target(self.sidebar_rows.get(self.selected_row), &self.categories)
    }

    /// Moves sidebar highlight to the next/previous selectable row (clamping at top/bottom).
    pub(crate) const fn move_sidebar(&mut self, delta: isize) {
        if let Some(next) = kerm_tui::clamp_index(self.selected_row, delta, self.sidebar_rows.len())
        {
            self.selected_row = next;
        }
    }

    /// Jumps sidebar highlight to the first (`top = true`) or last (`top = false`) selectable row.
    pub(crate) const fn jump_sidebar_edge(&mut self, top: bool) {
        if self.sidebar_rows.is_empty() {
            return;
        }
        self.selected_row = if top { 0 } else { self.sidebar_rows.len() - 1 };
    }

    /// Moves sidebar highlight to the next/previous visible channel row (used by `Alt+Up/Down`).
    pub(crate) fn move_sidebar_channel(&mut self, delta: isize) {
        self.step_sidebar_where(delta, |row| matches!(row, SidebarRow::Channel(_)));
    }

    fn step_sidebar_where(&mut self, delta: isize, pred: impl Fn(&SidebarRow) -> bool) {
        if delta == 0 {
            return;
        }
        let indices: Vec<usize> = self
            .sidebar_rows
            .iter()
            .enumerate()
            .filter_map(|(idx, row)| pred(row).then_some(idx))
            .collect();
        let next = match indices.binary_search(&self.selected_row) {
            Ok(pos) => kerm_tui::clamp_index(pos, delta, indices.len()),
            Err(insert_pos) => {
                let adjusted_delta = if delta > 0 { delta - 1 } else { delta };
                kerm_tui::clamp_index(insert_pos, adjusted_delta, indices.len())
            }
        };
        if let Some(pos) = next {
            self.selected_row = indices[pos];
        }
    }

    /// Moves sidebar highlight to `channel_id`, expanding its section if it is currently collapsed.
    ///
    /// Returns the selection outcome, including any server-backed category that was auto-expanded
    /// and should be synced via `PUT .../categories/:id`.
    #[must_use]
    pub(crate) fn select_channel_by_id(&mut self, channel_id: Uuid) -> ChannelSelection {
        let unchanged = |selected| ChannelSelection {
            selected,
            expanded_category: None,
        };
        if let Some(pos) = self.sidebar_channel_row(channel_id) {
            self.selected_row = pos;
            return unchanged(true);
        }
        let Some(section_id) = self.section_for_channel(channel_id) else {
            return unchanged(false);
        };
        if section_id == SECTION_MUTED && self.muted_visibility == MutedVisibility::Hidden {
            return unchanged(false);
        }
        let expanded_category = self.set_sidebar_section_collapsed(&section_id, false);
        if let Some(pos) = self.sidebar_channel_row(channel_id) {
            self.selected_row = pos;
            return ChannelSelection {
                selected: true,
                expanded_category,
            };
        }
        if !self.sidebar_unread_only && self.reveal_channel_in_section(&section_id, channel_id) {
            self.rebuild_sidebar();
        }
        let selected = self
            .sidebar_channel_row(channel_id)
            .inspect(|&pos| self.selected_row = pos)
            .is_some();
        ChannelSelection {
            selected,
            expanded_category,
        }
    }

    /// Sets `active_channel_id` and, when the unread-only sidebar filter is active, rebuilds the
    /// filtered sidebar and highlights `channel_id` so the active channel remains anchored.
    pub(crate) fn set_active_channel_and_sync_filter(&mut self, channel_id: Uuid) {
        self.active_channel_id = Some(channel_id);
        if self.sidebar_unread_only {
            self.rebuild_sidebar();
            self.select_channel_row_if_visible(channel_id);
        }
    }

    /// Moves sidebar highlight to `channel_id` if it is currently visible in `sidebar_rows`.
    pub(crate) fn select_channel_row_if_visible(&mut self, channel_id: Uuid) {
        if let Some(pos) = self.sidebar_channel_row(channel_id) {
            self.selected_row = pos;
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
        let prev_threads_view = self.is_threads_view_selected();
        let prev_drafts_view = self.is_drafts_view_selected();
        let prev_channel = self.selected_channel_id();
        let prev_header = self.selected_section_id().map(str::to_owned);
        let prev_show_more = self.selected_show_more_section_id().map(str::to_owned);
        let (sections, muted) = partition_sidebar_channels(&self.sidebar_build_context());

        self.channel_entries = sections
            .iter()
            .flat_map(|section| section.items.iter())
            .chain(muted.iter())
            .cloned()
            .collect();

        let (sections, muted) = if self.sidebar_unread_only {
            filter_unread_sections(sections, muted, self.active_channel_id)
        } else {
            (sections, muted)
        };

        let pinned_channel_id = match self.sidebar_move.as_ref().map(SidebarMoveSession::target) {
            Some(SidebarMoveTarget::Channel { channel_id, .. }) => Some(*channel_id),
            _ => None,
        };
        let mut rows = vec![SidebarRow::ThreadsView, SidebarRow::DraftsView];
        push_sidebar_sections(
            &mut rows,
            sections,
            muted,
            &SidebarSectionEmitConfig {
                muted_visibility: self.muted_visibility,
                unread_only: self.sidebar_unread_only,
                section_limits: &self.sidebar_section_limits,
                active_channel_id: self.active_channel_id,
                pinned_channel_id,
                categories: &self.categories,
                ephemeral_collapsed: &self.ephemeral_collapsed_sections,
            },
        );

        self.sidebar_rows = rows;
        if prev_threads_view {
            self.select_threads_view_row();
        } else if prev_drafts_view {
            self.select_drafts_view_row();
        } else {
            self.restore_selection(
                prev_channel,
                prev_header.as_deref(),
                prev_show_more.as_deref(),
            );
        }
    }

    fn restore_selection(
        &mut self,
        prev_channel: Option<Uuid>,
        prev_header: Option<&str>,
        prev_show_more: Option<&str>,
    ) {
        self.selected_row = resolve_sidebar_selection(
            &self.sidebar_rows,
            prev_header,
            prev_show_more,
            prev_channel.or(self.active_channel_id),
        )
        .unwrap_or(0);
    }
}
