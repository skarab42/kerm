//! Server-synced composer draft state and sidebar selection helpers on [`AppState`].

use kerm_chat_api::models::draft::Draft;
use kerm_chat_core::messages::ComposerPriority;
pub(crate) use kerm_chat_core::{
    domain::{DraftEntry, DraftKey},
    drafts::DraftStore,
};
use uuid::Uuid;

use super::{AppState, SidebarRow};

impl AppState {
    /// Replaces all workspace drafts with active entries from `drafts`.
    pub(crate) fn set_drafts(&mut self, drafts: Vec<Draft>) {
        self.drafts.set_from_api(drafts);
        self.clamp_drafts_view_selection();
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

    /// Updates or inserts a local draft when `message` differs from the stored value,
    /// rebuilding the sidebar on change.
    #[cfg(test)]
    pub(crate) fn upsert_local_draft(
        &mut self,
        channel_id: Uuid,
        root_id: Option<Uuid>,
        message: String,
    ) -> bool {
        if !self.drafts.upsert_local(channel_id, root_id, message, None) {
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
        self.clamp_drafts_view_selection();
        self.rebuild_sidebar();
        Some(removed)
    }

    /// Returns `true` when editing a regular or scheduled post in the channel (`false`) or thread
    /// (`true`) composer.
    #[must_use]
    pub(crate) fn is_editing_in(&self, in_thread: bool) -> bool {
        self.editing_post.is_some_and(|e| e.in_thread == in_thread)
            || self
                .editing_scheduled
                .as_ref()
                .is_some_and(|e| e.root_id.is_some() == in_thread)
    }

    /// Clears active edit mode (regular post or scheduled post) and restores any saved draft.
    pub(crate) fn exit_edit_mode(&mut self, in_thread: bool) {
        self.editing_post = None;
        self.editing_scheduled = None;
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
        self.restore_draft_into(channel_id, None);
    }

    /// Restores the saved thread draft into the thread composer (or clears it if none exists
    /// or the stored entry is a failed-delete draft awaiting retry).
    pub(crate) fn restore_thread_draft(&mut self, channel_id: Uuid, root_post_id: Uuid) {
        self.restore_draft_into(channel_id, Some(root_post_id));
    }

    fn restore_draft_into(&mut self, channel_id: Uuid, root_id: Option<Uuid>) {
        let in_thread = root_id.is_some();
        if self.is_editing_in(in_thread) {
            return;
        }
        let restored = self
            .drafts
            .restorable_draft(channel_id, root_id)
            .map(|entry| (entry.message.clone(), entry.priority.clone()));
        match (in_thread, restored) {
            (false, Some((msg, priority))) => {
                self.replace_composer_text(&msg);
                self.composer_priority = ComposerPriority::from_api_priority(priority.as_ref());
            }
            (false, None) => {
                self.clear_composer();
                self.composer_priority.reset();
            }
            (true, Some((msg, _))) => self.replace_thread_composer_text(&msg),
            (true, None) => self.clear_thread_composer(),
        }
    }
}

/// Resolves the sidebar row index to restore after rebuilding sidebar rows.
pub(super) fn resolve_sidebar_selection(
    rows: &[SidebarRow],
    prev_header: Option<&str>,
    prev_show_more: Option<&str>,
    target_channel: Option<Uuid>,
) -> Option<usize> {
    if let Some(header_id) = prev_header
        && let Some(pos) = rows
            .iter()
            .position(|row| matches!(row, SidebarRow::Header(h) if h.id == header_id))
    {
        return Some(pos);
    }
    if let Some(section_id) = prev_show_more
        && let Some(pos) = rows.iter().position(
            |row| matches!(row, SidebarRow::ShowMore { section_id: id, .. } if id == section_id),
        )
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
