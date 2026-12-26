//! Interactive state for the Composer Message Priority picker modal (`Alt+m` / `/priority`).

use kerm_chat_api::models::post::PostPriorityLevel;
use kerm_chat_core::messages::ComposerPriority;
use kerm_tui::wrap_index;

/// Interactive state for [`super::Overlay::PriorityPicker`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PriorityPickerState {
    /// Draft priority configuration edited inside the modal until applied with `Enter`.
    pub(crate) draft: ComposerPriority,
    /// Highlighted row index (`0..Self::ROW_COUNT`).
    pub(crate) selected: usize,
}

impl PriorityPickerState {
    /// Total number of interactive rows (3 radio levels + 2 option checkboxes).
    pub(crate) const ROW_COUNT: usize = 5;
    /// Row index for the `Standard` priority radio option.
    pub(crate) const ROW_STANDARD: usize = 0;
    /// Row index for the `Important` priority radio option.
    pub(crate) const ROW_IMPORTANT: usize = 1;
    /// Row index for the `Urgent` priority radio option.
    pub(crate) const ROW_URGENT: usize = 2;
    /// Row index for the `Request acknowledgement` checkbox.
    pub(crate) const ROW_ACK: usize = 3;
    /// Row index for the `Persistent notifications` checkbox.
    pub(crate) const ROW_PERSISTENT: usize = 4;

    /// Opens the picker initialized from the composer's current priority, highlighting its level.
    #[must_use]
    pub(crate) const fn open(current: ComposerPriority) -> Self {
        let selected = match current.level {
            PostPriorityLevel::Standard => Self::ROW_STANDARD,
            PostPriorityLevel::Important => Self::ROW_IMPORTANT,
            PostPriorityLevel::Urgent => Self::ROW_URGENT,
        };
        Self {
            draft: current,
            selected,
        }
    }

    /// Moves the highlighted row by `delta` with wrap-around across all 5 rows.
    pub(crate) fn move_by(&mut self, delta: isize) {
        if let Some(next) = wrap_index(self.selected, delta, Self::ROW_COUNT) {
            self.selected = next;
        }
    }

    /// Jumps selection to the first row (`Standard`).
    pub(crate) const fn jump_top(&mut self) {
        self.selected = Self::ROW_STANDARD;
    }

    /// Jumps selection to the last row (`Persistent notifications`).
    pub(crate) const fn jump_bottom(&mut self) {
        self.selected = Self::ROW_COUNT - 1;
    }

    /// Returns `true` when `row` can be toggled or selected under the current draft level.
    #[must_use]
    pub(crate) const fn is_row_enabled(&self, row: usize) -> bool {
        match row {
            Self::ROW_STANDARD..=Self::ROW_URGENT => true,
            Self::ROW_ACK => !self.draft.is_standard(),
            Self::ROW_PERSISTENT => matches!(self.draft.level, PostPriorityLevel::Urgent),
            _ => false,
        }
    }

    /// Activates `row` (selects a priority radio level or toggles an enabled checkbox).
    pub(crate) const fn activate_row(&mut self, row: usize) {
        match row {
            Self::ROW_STANDARD => self.draft.set_level(PostPriorityLevel::Standard),
            Self::ROW_IMPORTANT => self.draft.set_level(PostPriorityLevel::Important),
            Self::ROW_URGENT => self.draft.set_level(PostPriorityLevel::Urgent),
            Self::ROW_ACK => self.draft.set_requested_ack(!self.draft.requested_ack),
            Self::ROW_PERSISTENT => self
                .draft
                .set_persistent_notifications(!self.draft.persistent_notifications),
            _ => {}
        }
    }
}
