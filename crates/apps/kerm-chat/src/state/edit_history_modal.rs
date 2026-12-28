//! Interactive state for the Post Edit History modal overlay (`E`).

use kerm_chat_core::edit_history::PostRevision;
use uuid::Uuid;

/// Content presentation mode for the selected revision in the Edit History modal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum EditHistoryPreviewMode {
    /// Line- and inline-level diff against the chronological predecessor revision.
    #[default]
    Diff,
    /// Full rendered Markdown content of the selected revision.
    Full,
}

impl EditHistoryPreviewMode {
    /// Toggles between [`Self::Diff`] and [`Self::Full`].
    pub(crate) const fn toggle(&mut self) {
        *self = match self {
            Self::Diff => Self::Full,
            Self::Full => Self::Diff,
        };
    }
}

/// Interactive state for `Overlay::EditHistory` (`E` on an edited post).
#[derive(Debug, Clone)]
pub(crate) struct EditHistoryModalState {
    pub(crate) request_id: u64,
    pub(crate) post_id: Uuid,
    pub(crate) channel_id: Uuid,
    pub(crate) revisions: Vec<PostRevision>,
    pub(crate) selected: usize,
    pub(crate) preview_mode: EditHistoryPreviewMode,
    pub(crate) preview_scroll: usize,
    pub(crate) loading: bool,
    pub(crate) confirming_restore: bool,
    pub(crate) restoring: bool,
    pub(crate) error: Option<String>,
}

impl EditHistoryModalState {
    /// Creates a new Edit History modal in its initial loading state for `post_id`.
    #[must_use]
    pub(crate) const fn loading(request_id: u64, post_id: Uuid, channel_id: Uuid) -> Self {
        Self {
            request_id,
            post_id,
            channel_id,
            revisions: Vec::new(),
            selected: 0,
            preview_mode: EditHistoryPreviewMode::Diff,
            preview_scroll: 0,
            loading: true,
            confirming_restore: false,
            restoring: false,
            error: None,
        }
    }

    /// Returns `true` while either the initial history fetch or a version restore is in flight.
    #[must_use]
    pub(crate) const fn is_busy(&self) -> bool {
        self.loading || self.restoring
    }

    /// Returns the currently highlighted revision, if any.
    #[must_use]
    pub(crate) fn selected_revision(&self) -> Option<&PostRevision> {
        self.revisions.get(self.selected)
    }

    /// Selects `idx` (clamped to `revisions`), resetting scroll, confirmation, and inline error.
    pub(crate) fn select_index(&mut self, idx: usize) {
        if self.revisions.is_empty() {
            self.selected = 0;
        } else {
            self.selected = idx.min(self.revisions.len() - 1);
        }
        self.preview_scroll = 0;
        self.confirming_restore = false;
        self.error = None;
    }

    /// Moves the revision selection by `delta` (clamped at list bounds).
    pub(crate) fn move_selection(&mut self, delta: isize) {
        if self.revisions.is_empty() {
            self.selected = 0;
            return;
        }
        let max_idx = self.revisions.len() - 1;
        let next = if delta < 0 {
            self.selected.saturating_sub(delta.unsigned_abs())
        } else {
            self.selected
                .saturating_add(delta.unsigned_abs())
                .min(max_idx)
        };
        if next != self.selected {
            self.selected = next;
            self.preview_scroll = 0;
            self.confirming_restore = false;
        }
        self.error = None;
    }

    /// Selects the newest revision (`index 0`).
    pub(crate) fn select_first(&mut self) {
        self.select_index(0);
    }

    /// Selects the oldest revision (`index len - 1`).
    pub(crate) fn select_last(&mut self) {
        self.select_index(self.revisions.len().saturating_sub(1));
    }

    /// Toggles preview presentation between Diff and Full, resetting preview scroll.
    pub(crate) const fn toggle_preview_mode(&mut self) {
        self.preview_mode.toggle();
        self.preview_scroll = 0;
    }

    /// Scrolls the preview pane vertically by `delta` lines, clamped to `0..=max_scroll`.
    pub(crate) fn scroll_preview(&mut self, delta: isize, max_scroll: usize) {
        let next = if delta < 0 {
            self.preview_scroll.saturating_sub(delta.unsigned_abs())
        } else {
            self.preview_scroll
                .saturating_add(delta.unsigned_abs())
                .min(max_scroll)
        };
        self.preview_scroll = next;
    }
}

impl PartialEq for EditHistoryModalState {
    fn eq(&self, other: &Self) -> bool {
        self.request_id == other.request_id
            && self.post_id == other.post_id
            && self.channel_id == other.channel_id
            && self.selected == other.selected
            && self.preview_mode == other.preview_mode
            && self.preview_scroll == other.preview_scroll
            && self.loading == other.loading
            && self.confirming_restore == other.confirming_restore
            && self.restoring == other.restoring
            && self.error == other.error
            && revisions_equal(&self.revisions, &other.revisions)
    }
}

impl Eq for EditHistoryModalState {}

fn revisions_equal(a: &[PostRevision], b: &[PostRevision]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(lhs, rhs)| {
            lhs.id == rhs.id
                && lhs.version_number == rhs.version_number
                && lhs.is_current == rhs.is_current
                && lhs.timestamp_ms == rhs.timestamp_ms
                && lhs.message == rhs.message
        })
}
