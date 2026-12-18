//! Server-synced composer draft state and sidebar draft section builder on [`AppState`].

use kerm_chat_api::models::draft::Draft;
pub(crate) use kerm_chat_core::{
    domain::{DraftEntry, DraftKey},
    drafts::DraftStore,
};
use uuid::Uuid;

use super::{AppState, SidebarHeader, SidebarRow, SidebarSectionTitle};

/// Stable sidebar section identifier for Drafts.
pub(super) const SECTION_DRAFTS: &str = "drafts";

impl AppState {
    /// Replaces all workspace drafts with active entries from `drafts`.
    pub(crate) fn set_drafts(&mut self, drafts: Vec<Draft>) {
        self.drafts.set_from_api(drafts);
    }

    /// Returns `true` when `channel_id` has an active channel-level draft.
    #[must_use]
    pub(crate) fn has_channel_draft(&self, channel_id: Uuid) -> bool {
        self.drafts.has_channel_draft(channel_id)
    }

    /// Returns the stored draft message for `(channel_id, root_id)`, if any.
    #[must_use]
    pub(crate) fn draft_message(&self, channel_id: Uuid, root_id: Option<Uuid>) -> Option<&str> {
        self.drafts.message(channel_id, root_id)
    }

    /// Returns the draft entry currently highlighted in the sidebar, if any.
    #[must_use]
    pub(crate) fn selected_draft_entry(&self) -> Option<&DraftEntry> {
        let SidebarRow::Draft(entry) = self.sidebar_rows.get(self.selected_row)? else {
            return None;
        };
        Some(entry)
    }

    /// Updates or inserts a local draft when `message` differs from the stored value,
    /// rebuilding the sidebar on change.
    #[cfg(test)]
    pub(crate) fn upsert_local_draft(
        &mut self,
        channel_id: Uuid,
        root_id: Option<Uuid>,
        message: String,
    ) -> bool {
        if !self.drafts.upsert_local(channel_id, root_id, message) {
            return false;
        }
        self.rebuild_sidebar();
        true
    }

    /// Removes and returns a local draft if present, rebuilding the sidebar.
    pub(crate) fn take_local_draft(
        &mut self,
        channel_id: Uuid,
        root_id: Option<Uuid>,
    ) -> Option<DraftEntry> {
        let removed = self.drafts.take_local(channel_id, root_id)?;
        self.rebuild_sidebar();
        Some(removed)
    }

    /// Clears active edit mode and restores any saved draft for that composer (or clears it).
    pub(crate) fn exit_edit_mode(&mut self, in_thread: bool) {
        self.editing_post = None;
        if in_thread {
            if let Some((ch_id, root_id)) = self
                .thread
                .as_deref()
                .map(|t| (t.session.channel_id, t.session.root_post_id))
            {
                self.restore_thread_draft(ch_id, root_id);
            } else {
                self.clear_thread_composer();
            }
        } else if let Some(ch_id) = self.active_channel_id {
            self.restore_channel_draft(ch_id);
        } else {
            self.clear_composer();
        }
    }

    /// Restores the saved channel draft into the main composer (or clears it if none exists
    /// or the stored entry is a failed-delete draft awaiting retry).
    pub(crate) fn restore_channel_draft(&mut self, channel_id: Uuid) {
        if self.editing_post.is_some_and(|e| !e.in_thread) {
            return;
        }
        if let Some(message) = self.drafts.restorable_message(channel_id, None) {
            let message = message.to_owned();
            self.replace_composer_text(&message);
        } else {
            self.clear_composer();
        }
    }

    /// Restores the saved thread draft into the thread composer (or clears it if none exists
    /// or the stored entry is a failed-delete draft awaiting retry).
    pub(crate) fn restore_thread_draft(&mut self, channel_id: Uuid, root_post_id: Uuid) {
        if self.editing_post.is_some_and(|e| e.in_thread) {
            return;
        }
        if let Some(message) = self
            .drafts
            .restorable_message(channel_id, Some(root_post_id))
        {
            let message = message.to_owned();
            self.replace_thread_composer_text(&message);
        } else {
            self.clear_thread_composer();
        }
    }
}

/// Resolves the sidebar row index to restore after rebuilding sidebar rows.
pub(super) fn resolve_sidebar_selection(
    rows: &[SidebarRow],
    prev_header: Option<&str>,
    prev_draft: Option<(DraftKey, usize)>,
    target_channel: Option<Uuid>,
) -> Option<usize> {
    if let Some(header_id) = prev_header
        && let Some(pos) = rows
            .iter()
            .position(|row| matches!(row, SidebarRow::Header(h) if h.id == header_id))
    {
        return Some(pos);
    }
    if let Some((draft_key, prev_row)) = prev_draft
        && let Some(pos) = resolve_draft_row(rows, draft_key, prev_row)
    {
        return Some(pos);
    }
    if let Some(target) = target_channel
        && let Some(pos) = rows
            .iter()
            .position(|row| matches!(row, SidebarRow::Channel(entry) if entry.channel.id == target))
    {
        return Some(pos);
    }
    rows.iter()
        .position(|row| matches!(row, SidebarRow::Channel(_)))
        .or_else(|| {
            rows.iter()
                .position(|row| matches!(row, SidebarRow::Header(_)))
        })
}

/// Resolves the sidebar row index for a previously selected draft after a sidebar rebuild.
///
/// Keeps focus on the same draft key if still present, or clamps to an adjacent remaining
/// [`SidebarRow::Draft`] row when the selected draft was deleted.
pub(super) fn resolve_draft_row(
    rows: &[SidebarRow],
    prev_draft: DraftKey,
    prev_row: usize,
) -> Option<usize> {
    if let Some(pos) = rows
        .iter()
        .position(|row| matches!(row, SidebarRow::Draft(entry) if entry.key() == prev_draft))
    {
        return Some(pos);
    }
    [prev_row, prev_row.saturating_sub(1)]
        .into_iter()
        .find(|&idx| matches!(rows.get(idx), Some(SidebarRow::Draft(_))))
}

/// Appends the collapsible `DRAFTS` sidebar section sorted by `update_at` descending.
pub(super) fn push_drafts_section(
    rows: &mut Vec<SidebarRow>,
    id: &str,
    title: SidebarSectionTitle,
    drafts: &DraftStore,
    collapsed: bool,
) {
    if drafts.is_empty() {
        return;
    }
    rows.push(SidebarRow::Header(SidebarHeader {
        id: id.to_owned(),
        title,
        collapsed,
        item_count: drafts.len(),
        unread_mentions: 0,
        unread_count: 0,
    }));
    if !collapsed {
        rows.extend(
            drafts
                .sorted_entries()
                .into_iter()
                .map(|entry| SidebarRow::Draft(Box::new(entry))),
        );
    }
}
