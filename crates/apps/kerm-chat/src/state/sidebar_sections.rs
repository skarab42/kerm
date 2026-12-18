//! Collapsible sidebar section helpers on [`AppState`] backed by [`kerm_chat_core::sidebar`].

use kerm_chat_core::sidebar::{
    SECTION_MUTED, SidebarBuildContext, section_for_channel as core_section_for_channel,
};
pub(crate) use kerm_chat_core::{domain::effective_mention_count, model::dm_peer_id};
use uuid::Uuid;

use super::{AppState, MutedVisibility, SidebarRow};

impl AppState {
    /// Builds a borrowed [`SidebarBuildContext`] from the active workspace state.
    #[must_use]
    pub(super) fn sidebar_build_context(&self) -> SidebarBuildContext<'_> {
        SidebarBuildContext {
            me_id: self.me.as_ref().map(|m| m.id),
            channels: &self.channels,
            members: &self.members,
            categories: &self.categories,
            category_order: &self.category_order,
            users: &self.users,
            statuses: &self.statuses,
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
        core_section_for_channel(channel_id, &self.sidebar_build_context())
    }

    fn sorted_collapsed_sections(&self) -> Vec<String> {
        let mut list: Vec<String> = self.collapsed_sections.iter().cloned().collect();
        list.sort();
        list
    }
}
