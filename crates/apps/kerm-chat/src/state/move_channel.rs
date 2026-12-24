//! Interactive state for the `Move to…` sidebar category picker modal (`M`).

use kerm_chat_core::sidebar::MoveTarget;
use kerm_tui::wrap_index;
use uuid::Uuid;

/// Interactive state for moving a channel to another sidebar category (`M`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MoveChannelModalState {
    pub(crate) channel_id: Uuid,
    pub(crate) channel_label: String,
    pub(crate) targets: Vec<MoveTarget>,
    pub(crate) selected: usize,
}

impl MoveChannelModalState {
    /// Opens the modal highlighting the channel's current category if present, else the first item.
    #[must_use]
    pub(crate) fn open(channel_id: Uuid, channel_label: String, targets: Vec<MoveTarget>) -> Self {
        let selected = targets.iter().position(|t| t.is_current).unwrap_or(0);
        Self {
            channel_id,
            channel_label,
            targets,
            selected,
        }
    }

    /// Moves the highlighted target row by `delta` with wrap-around.
    pub(crate) fn move_by(&mut self, delta: isize) {
        if let Some(idx) = wrap_index(self.selected, delta, self.targets.len()) {
            self.selected = idx;
        }
    }
}
