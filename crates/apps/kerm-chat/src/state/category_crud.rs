//! Interactive modal states for creating, renaming, and deleting custom sidebar categories.

/// Operation mode for [`CategoryInputModalState`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CategoryInputMode {
    /// Creating a new custom sidebar category (`c` in sidebar).
    Create,
    /// Renaming an existing custom sidebar category (`r` / `F2` on its header).
    Rename {
        category_id: String,
        original_name: String,
    },
}

/// Interactive single-line input modal shared between Create and Rename custom category flows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CategoryInputModalState {
    pub(crate) mode: CategoryInputMode,
    pub(crate) input: String,
    pub(crate) error: Option<String>,
    pub(crate) submitting: bool,
}

impl CategoryInputModalState {
    /// Opens the modal in Create mode with an empty input field.
    #[must_use]
    pub(crate) const fn open_create() -> Self {
        Self {
            mode: CategoryInputMode::Create,
            input: String::new(),
            error: None,
            submitting: false,
        }
    }

    /// Opens the modal in Rename mode prefilled with the category's current display name.
    #[must_use]
    pub(crate) fn open_rename(category_id: String, current_name: String) -> Self {
        let input = crate::format::sanitize_terminal_text(&current_name);
        Self {
            mode: CategoryInputMode::Rename {
                category_id,
                original_name: current_name,
            },
            input,
            error: None,
            submitting: false,
        }
    }

    /// Returns the single-line category name currently entered in the modal input.
    #[must_use]
    pub(crate) const fn text(&self) -> &str {
        self.input.as_str()
    }
}

/// Interactive confirmation modal state for deleting a custom sidebar category (`d` / `Delete`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CategoryDeleteConfirmState {
    pub(crate) category_id: String,
    pub(crate) display_name: String,
}
