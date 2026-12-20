//! Interactive state for the `/reminders` modal overlay.

use kerm_chat_core::reminders::ReminderEntry;
use kerm_tui::wrap_index;
use uuid::Uuid;

/// Interactive state for `Overlay::RemindersModal` (`/reminders`).
#[derive(Debug, Clone)]
pub(crate) struct RemindersModalState {
    pub(crate) loading: bool,
    pub(crate) entries: Vec<ReminderEntry>,
    pub(crate) selected: usize,
    pub(crate) deleting_id: Option<Uuid>,
    pub(crate) error: Option<String>,
}

impl RemindersModalState {
    /// Creates a new reminders modal in its initial loading state.
    #[must_use]
    pub(crate) const fn loading() -> Self {
        Self {
            loading: true,
            entries: Vec::new(),
            selected: 0,
            deleting_id: None,
            error: None,
        }
    }

    /// Returns `true` while loading reminders or canceling a reminder so spinners animate.
    #[must_use]
    pub(crate) const fn is_busy(&self) -> bool {
        self.loading || self.deleting_id.is_some()
    }

    /// Clamps `selected` to the valid range of `entries`.
    pub(crate) const fn clamp_selected(&mut self) {
        if self.entries.is_empty() {
            self.selected = 0;
        } else if self.selected >= self.entries.len() {
            self.selected = self.entries.len() - 1;
        }
    }

    /// Returns the currently highlighted reminder entry, if any.
    #[must_use]
    pub(crate) fn selected_entry(&self) -> Option<&ReminderEntry> {
        self.entries.get(self.selected)
    }

    /// Moves the highlighted reminder selection by `delta` with wrap-around.
    pub(crate) fn move_selection(&mut self, delta: isize) {
        if let Some(next) = wrap_index(self.selected, delta, self.entries.len()) {
            self.selected = next;
        }
    }

    /// Selects the first reminder entry, if any.
    pub(crate) const fn select_first(&mut self) {
        self.selected = 0;
    }

    /// Selects the last reminder entry, if any.
    pub(crate) const fn select_last(&mut self) {
        self.selected = self.entries.len().saturating_sub(1);
    }
}

impl PartialEq for RemindersModalState {
    fn eq(&self, other: &Self) -> bool {
        self.loading == other.loading
            && self.selected == other.selected
            && self.deleting_id == other.deleting_id
            && self.error == other.error
            && entries_equal(&self.entries, &other.entries)
    }
}

impl Eq for RemindersModalState {}

fn entries_equal(a: &[ReminderEntry], b: &[ReminderEntry]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(lhs, rhs)| {
            lhs.id == rhs.id
                && lhs.post_id == rhs.post_id
                && lhs.planned_at_ms == rhs.planned_at_ms
                && lhs.planned_at_raw == rhs.planned_at_raw
                && lhs.post.as_ref().map(|p| (p.id, p.message.as_str()))
                    == rhs.post.as_ref().map(|p| (p.id, p.message.as_str()))
        })
}
