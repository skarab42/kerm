//! Collapsible sidebar section helpers on [`AppState`] backed by [`kerm_chat_core::sidebar`].

use std::collections::HashSet;

use kerm_chat_core::sidebar::{
    SECTION_MUTED, SIDEBAR_SECTION_EXPAND_STEP, SIDEBAR_SECTION_INITIAL_LIMIT, SidebarBuildContext,
    category_matches_section_id, partition_sidebar_channels,
    section_for_channel as core_section_for_channel,
};
pub(crate) use kerm_chat_core::{domain::effective_mention_count, model::dm_peer_id};
use uuid::Uuid;

use super::{AppState, MutedVisibility, SidebarRow};

/// Server-backed category whose `collapsed` flag was optimistically updated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CategoryCollapseChange {
    /// Server category ID (`ChannelCategory::id`).
    pub(crate) category_id: String,
    /// Previous `collapsed` value before the optimistic update (for rollback on error).
    pub(crate) previous_collapsed: bool,
}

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

    /// Returns `true` when `section_id` is currently collapsed.
    ///
    /// Reads `ChannelCategory.collapsed` for server-backed categories, `muted_visibility` for
    /// `SECTION_MUTED` (collapsed by default), and ephemeral in-memory state for synthetic
    /// fallback sections.
    #[must_use]
    pub(crate) fn is_section_collapsed(&self, section_id: &str) -> bool {
        if section_id == SECTION_MUTED {
            return self.muted_visibility != MutedVisibility::Expanded;
        }
        if let Some(cat) = self
            .categories
            .iter()
            .find(|cat| category_matches_section_id(cat, section_id))
        {
            return cat.collapsed;
        }
        self.ephemeral_collapsed_sections.contains(section_id)
    }

    /// Toggles collapse state for `section_id`, returning `Some` when a server-backed category
    /// changed and should be synced to kChat (`None` for no-ops and ephemeral synthetic sections).
    pub(crate) fn toggle_sidebar_section(
        &mut self,
        section_id: &str,
    ) -> Option<CategoryCollapseChange> {
        let now_collapsed = !self.is_section_collapsed(section_id);
        self.set_sidebar_section_collapsed(section_id, now_collapsed)
    }

    /// Sets collapse state for `section_id`, returning `Some` when a server-backed category
    /// changed and should be synced to kChat (`None` for no-ops and ephemeral synthetic sections).
    pub(crate) fn set_sidebar_section_collapsed(
        &mut self,
        section_id: &str,
        collapsed: bool,
    ) -> Option<CategoryCollapseChange> {
        let (changed, server_change) = if section_id == SECTION_MUTED {
            (self.muted_visibility.set_collapsed(collapsed), None)
        } else if let Some(cat) = self
            .categories
            .iter_mut()
            .find(|cat| category_matches_section_id(cat, section_id))
        {
            if cat.collapsed == collapsed {
                (false, None)
            } else {
                let previous_collapsed = cat.collapsed;
                let category_id = cat.id.clone();
                cat.collapsed = collapsed;
                (
                    true,
                    Some(CategoryCollapseChange {
                        category_id,
                        previous_collapsed,
                    }),
                )
            }
        } else {
            let changed = if collapsed {
                self.ephemeral_collapsed_sections
                    .insert(section_id.to_owned())
            } else {
                self.ephemeral_collapsed_sections.remove(section_id)
            };
            (changed, None)
        };
        if !changed {
            return None;
        }
        if collapsed {
            self.sidebar_section_limits.remove(section_id);
        }
        self.rebuild_sidebar();
        if let Some(pos) = self
            .sidebar_rows
            .iter()
            .position(|row| matches!(row, SidebarRow::Header(h) if h.id == section_id))
        {
            self.selected_row = pos;
        }
        server_change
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

    /// Returns the current visible-row cap for `section_id` (defaulting to
    /// [`SIDEBAR_SECTION_INITIAL_LIMIT`]).
    #[must_use]
    pub(crate) fn section_visible_limit(&self, section_id: &str) -> usize {
        self.sidebar_section_limits
            .get(section_id)
            .copied()
            .unwrap_or(SIDEBAR_SECTION_INITIAL_LIMIT)
    }

    /// Advances the visible-row limit for `section_id` by [`SIDEBAR_SECTION_EXPAND_STEP`],
    /// rebuilds the sidebar, and focuses the first newly revealed channel in that section.
    pub(crate) fn expand_sidebar_section_limit(&mut self, section_id: &str) {
        let previously_visible: HashSet<Uuid> = self
            .visible_channel_rows_in_section(section_id)
            .into_iter()
            .map(|(_, id)| id)
            .collect();
        let next_limit = self
            .section_visible_limit(section_id)
            .max(previously_visible.len())
            .saturating_add(SIDEBAR_SECTION_EXPAND_STEP);
        self.sidebar_section_limits
            .insert(section_id.to_owned(), next_limit);
        self.rebuild_sidebar();
        if let Some((pos, _)) = self
            .visible_channel_rows_in_section(section_id)
            .into_iter()
            .find(|(_, id)| !previously_visible.contains(id))
        {
            self.selected_row = pos;
        }
    }

    /// Raises `section_id`'s visible limit when `channel_id` is currently hidden behind `ShowMore`.
    pub(super) fn reveal_channel_in_section(&mut self, section_id: &str, channel_id: Uuid) -> bool {
        let (sections, muted) = partition_sidebar_channels(&self.sidebar_build_context());
        let idx = if section_id == SECTION_MUTED {
            muted.iter().position(|e| e.channel.id == channel_id)
        } else {
            sections
                .iter()
                .find(|s| s.id == section_id)
                .and_then(|s| s.items.iter().position(|e| e.channel.id == channel_id))
        };
        let Some(idx) = idx else {
            return false;
        };
        let needed = idx.saturating_add(1);
        if needed > self.section_visible_limit(section_id) {
            self.sidebar_section_limits
                .insert(section_id.to_owned(), needed);
            true
        } else {
            false
        }
    }

    fn visible_channel_rows_in_section(&self, section_id: &str) -> Vec<(usize, Uuid)> {
        let Some(header_idx) = self
            .sidebar_rows
            .iter()
            .position(|row| matches!(row, SidebarRow::Header(h) if h.id == section_id))
        else {
            return Vec::new();
        };
        self.sidebar_rows[header_idx + 1..]
            .iter()
            .enumerate()
            .take_while(|(_, row)| matches!(row, SidebarRow::Channel(_)))
            .filter_map(|(offset, row)| match row {
                SidebarRow::Channel(entry) => Some((header_idx + 1 + offset, entry.channel.id)),
                _ => None,
            })
            .collect()
    }
}
