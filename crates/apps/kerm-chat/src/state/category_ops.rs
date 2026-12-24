//! Modal states for sidebar category sort mode selection and mark-category-read confirmation.

use kerm_chat_api::models::channel::CategorySorting;
use kerm_tui::wrap_index;
use uuid::Uuid;

/// Interactive confirmation state for marking all unread channels in a sidebar section as read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CategoryMarkReadConfirmState {
    /// Human-readable section/category display title for copy and confirmation banner.
    pub(crate) title: String,
    /// Unread channel IDs in this section to mark as read.
    pub(crate) channel_ids: Vec<Uuid>,
}

/// Interactive sort mode picker state for a server-backed sidebar category (`s`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CategorySortModalState {
    /// Server category ID (`ChannelCategory::id`).
    pub(crate) category_id: String,
    /// Human-readable category display title.
    pub(crate) title: String,
    /// Current effective sort mode of the category.
    pub(crate) current: CategorySorting,
    /// Highlighted option index into [`Self::OPTIONS`].
    pub(crate) selected: usize,
}

impl CategorySortModalState {
    /// Ordered selectable sort modes displayed in the picker.
    pub(crate) const OPTIONS: [CategorySorting; 3] = [
        CategorySorting::Manual,
        CategorySorting::Alphabetical,
        CategorySorting::Recent,
    ];

    /// Opens the picker pre-selecting the category's current effective sort mode.
    #[must_use]
    pub(crate) fn open(category_id: String, title: String, current: CategorySorting) -> Self {
        let selected = Self::OPTIONS
            .iter()
            .position(|&mode| mode == current)
            .unwrap_or(0);
        Self {
            category_id,
            title,
            current,
            selected,
        }
    }

    /// Moves the highlighted option by `delta` with wrap-around.
    pub(crate) fn move_by(&mut self, delta: isize) {
        if let Some(next) = wrap_index(self.selected, delta, Self::OPTIONS.len()) {
            self.selected = next;
        }
    }

    /// Returns the currently highlighted [`CategorySorting`] mode.
    #[must_use]
    pub(crate) const fn selected_sorting(&self) -> CategorySorting {
        Self::OPTIONS[self.selected]
    }
}
