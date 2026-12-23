//! Collapsible sidebar section helpers on [`AppState`] backed by [`kerm_chat_core::sidebar`].

use kerm_chat_core::sidebar::{
    SECTION_MUTED, SidebarBuildContext, bump_section_visible_limit, category_matches_section_id,
    ensure_section_limit, first_newly_revealed_row,
    is_section_collapsed as core_is_section_collapsed, required_section_limit_for_channel,
    section_for_channel as core_section_for_channel,
};
pub(crate) use kerm_chat_core::{domain::effective_mention_count, model::dm_peer_id};
use uuid::Uuid;

use super::{AppState, SidebarRow};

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
        core_is_section_collapsed(
            section_id,
            self.muted_visibility,
            &self.categories,
            &self.ephemeral_collapsed_sections,
        )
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

    /// Advances the visible-row limit for `section_id` by
    /// [`kerm_chat_core::sidebar::SIDEBAR_SECTION_EXPAND_STEP`], rebuilds the sidebar, and
    /// focuses the first newly revealed channel in that section.
    pub(crate) fn expand_sidebar_section_limit(&mut self, section_id: &str) {
        let previously_visible = bump_section_visible_limit(
            &mut self.sidebar_section_limits,
            &self.sidebar_rows,
            section_id,
        );
        self.rebuild_sidebar();
        if let Some(pos) =
            first_newly_revealed_row(&self.sidebar_rows, section_id, &previously_visible)
        {
            self.selected_row = pos;
        }
    }

    /// Raises `section_id`'s visible limit when `channel_id` is currently hidden behind `ShowMore`.
    pub(super) fn reveal_channel_in_section(&mut self, section_id: &str, channel_id: Uuid) -> bool {
        let Some(needed) = required_section_limit_for_channel(
            section_id,
            channel_id,
            &self.sidebar_build_context(),
        ) else {
            return false;
        };
        ensure_section_limit(&mut self.sidebar_section_limits, section_id, needed)
    }
}
