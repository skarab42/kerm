//! Server-synced composer draft state and sidebar draft section builder on [`AppState`].

use std::{
    collections::HashMap,
    time::{SystemTime, UNIX_EPOCH},
};

use kerm_chat_api::models::draft::Draft;
use uuid::Uuid;

use super::{AppState, SidebarHeader, SidebarRow};

/// Stable sidebar section identifier for Drafts.
pub(super) const SECTION_DRAFTS: &str = "drafts";

/// Composite key matching kChat's draft primary key `(channel_id, root_id)`.
pub(crate) type DraftKey = (Uuid, Option<Uuid>);

/// Local representation of an active channel or thread composer draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DraftEntry {
    pub(crate) channel_id: Uuid,
    pub(crate) root_id: Option<Uuid>,
    pub(crate) message: String,
    pub(crate) update_at: u64,
    /// `true` when this entry was restored after a failed server `DELETE` and is awaiting retry.
    pub(crate) delete_failed: bool,
}

impl DraftEntry {
    /// Builds a [`DraftEntry`] from a server [`Draft`] payload.
    #[must_use]
    pub(crate) fn from_api(draft: Draft) -> Self {
        Self {
            channel_id: draft.channel_id,
            root_id: draft.root_id,
            message: draft.message,
            update_at: draft.update_at.max(draft.create_at),
            delete_failed: false,
        }
    }

    /// Returns the composite `(channel_id, root_id)` key for this draft.
    #[must_use]
    pub(crate) const fn key(&self) -> DraftKey {
        (self.channel_id, self.root_id)
    }
}

impl AppState {
    /// Replaces all workspace drafts with active entries from `drafts`.
    pub(crate) fn set_drafts(&mut self, drafts: Vec<Draft>) {
        self.drafts.clear();
        for draft in drafts {
            if draft.is_active_draft() {
                let entry = DraftEntry::from_api(draft);
                self.drafts.insert(entry.key(), entry);
            }
        }
    }

    /// Returns `true` when `channel_id` has an active channel-level draft.
    #[must_use]
    pub(crate) fn has_channel_draft(&self, channel_id: Uuid) -> bool {
        self.drafts.contains_key(&(channel_id, None))
    }

    /// Returns the stored draft message for `(channel_id, root_id)`, if any.
    #[must_use]
    pub(crate) fn draft_message(&self, channel_id: Uuid, root_id: Option<Uuid>) -> Option<&str> {
        self.drafts
            .get(&(channel_id, root_id))
            .map(|entry| entry.message.as_str())
    }

    /// Returns the draft entry currently highlighted in the sidebar, if any.
    #[must_use]
    pub(crate) fn selected_draft_entry(&self) -> Option<&DraftEntry> {
        let SidebarRow::Draft(entry) = self.sidebar_rows.get(self.selected_row)? else {
            return None;
        };
        Some(entry)
    }

    /// Updates or inserts a local draft when `message` differs from the stored value.
    ///
    /// Returns `true` if the stored draft changed and the sidebar was rebuilt.
    pub(crate) fn upsert_local_draft(
        &mut self,
        channel_id: Uuid,
        root_id: Option<Uuid>,
        message: String,
    ) -> bool {
        let key = (channel_id, root_id);
        if self
            .drafts
            .get(&key)
            .is_some_and(|existing| !existing.delete_failed && existing.message == message)
        {
            return false;
        }
        self.drafts.insert(
            key,
            DraftEntry {
                channel_id,
                root_id,
                message,
                update_at: current_unix_ms(),
                delete_failed: false,
            },
        );
        self.rebuild_sidebar();
        true
    }

    /// Removes and returns a local draft if present, rebuilding the sidebar.
    pub(crate) fn take_local_draft(
        &mut self,
        channel_id: Uuid,
        root_id: Option<Uuid>,
    ) -> Option<DraftEntry> {
        let removed = self.drafts.remove(&(channel_id, root_id))?;
        self.rebuild_sidebar();
        Some(removed)
    }

    /// Restores a draft entry whose server deletion failed unless a newer draft already exists.
    ///
    /// Returns `true` when the entry was restored and the sidebar was rebuilt.
    pub(crate) fn restore_failed_delete_draft(&mut self, entry: DraftEntry) -> bool {
        let key = entry.key();
        if self.drafts.contains_key(&key) {
            return false;
        }
        self.drafts.insert(key, entry);
        self.rebuild_sidebar();
        true
    }

    /// Returns `true` when `(channel_id, root_id)` is a restored draft pending retryable deletion.
    #[must_use]
    pub(crate) fn is_failed_delete_draft(&self, channel_id: Uuid, root_id: Option<Uuid>) -> bool {
        self.drafts
            .get(&(channel_id, root_id))
            .is_some_and(|entry| entry.delete_failed)
    }

    /// Clears active edit mode and restores any saved draft for that composer (or clears it).
    pub(crate) fn exit_edit_mode(&mut self, in_thread: bool) {
        self.editing_post = None;
        if in_thread {
            if let Some((ch_id, root_id)) = self
                .thread
                .as_deref()
                .map(|t| (t.channel_id, t.root_post_id))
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
        if let Some(entry) = self.drafts.get(&(channel_id, None))
            && !entry.delete_failed
        {
            let message = entry.message.clone();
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
        if let Some(entry) = self.drafts.get(&(channel_id, Some(root_post_id)))
            && !entry.delete_failed
        {
            let message = entry.message.clone();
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
    title: &str,
    drafts: &HashMap<DraftKey, DraftEntry>,
    collapsed: bool,
) {
    if drafts.is_empty() {
        return;
    }
    if !rows.is_empty() {
        rows.push(SidebarRow::Spacer);
    }
    rows.push(SidebarRow::Header(SidebarHeader {
        id: id.to_owned(),
        title: title.to_owned(),
        collapsed,
        item_count: drafts.len(),
        unread_mentions: 0,
        unread_count: 0,
    }));
    if !collapsed {
        let mut sorted: Vec<DraftEntry> = drafts.values().cloned().collect();
        sorted.sort_by_key(|d| (std::cmp::Reverse(d.update_at), d.channel_id, d.root_id));
        rows.extend(
            sorted
                .into_iter()
                .map(|entry| SidebarRow::Draft(Box::new(entry))),
        );
    }
}

fn current_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}
