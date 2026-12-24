//! Interactive state for the contextual sidebar Actions modal (`a`).

use kerm_chat_core::sidebar::SidebarMenuAction;
use kerm_tui::wrap_index;

/// Interactive state for the contextual sidebar Actions modal (`a`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SidebarActionsModalState {
    pub(crate) target_label: String,
    pub(crate) actions: Vec<SidebarMenuAction>,
    pub(crate) selected: usize,
}

impl SidebarActionsModalState {
    /// Moves the highlighted action row by `delta` with wrap-around.
    pub(crate) fn move_by(&mut self, delta: isize) {
        if let Some(idx) = wrap_index(self.selected, delta, self.actions.len()) {
            self.selected = idx;
        }
    }

    /// Jumps selection to the first (`first == true`) or last (`first == false`) action.
    pub(crate) const fn jump_edge(&mut self, first: bool) {
        self.selected = if first || self.actions.is_empty() {
            0
        } else {
            self.actions.len() - 1
        };
    }
}
