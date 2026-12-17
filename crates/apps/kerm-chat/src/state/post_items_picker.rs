//! State types for the multi-item post picker modal (`o`, `s`, `g`).

use kerm_chat_api::models::post::FileInfo;
use kerm_chat_core::attachments::{OpenableItem, PermalinkTarget};

/// Action performed when confirming an item in [`PostItemsPickerState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PostItemAction {
    Open,
    Save,
    JumpPermalink,
}

/// Selectable entry inside the post items picker modal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PostPickerItem {
    File(FileInfo),
    Link { label: Option<String>, url: String },
    Permalink(PermalinkTarget),
}

impl From<OpenableItem> for PostPickerItem {
    fn from(item: OpenableItem) -> Self {
        match item {
            OpenableItem::File(file) => Self::File(file),
            OpenableItem::Link { label, url } => Self::Link { label, url },
        }
    }
}

/// Interactive state for the centered post items picker modal (`o`, `s`, `g` on 2+ items).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PostItemsPickerState {
    pub(crate) action: PostItemAction,
    pub(crate) items: Vec<PostPickerItem>,
    pub(crate) selected: usize,
}

impl PostItemsPickerState {
    /// Moves the highlighted selection by `delta` with wrap-around.
    pub(crate) fn move_by(&mut self, delta: isize) {
        if let Some(idx) = kerm_tui::wrap_index(self.selected, delta, self.items.len()) {
            self.selected = idx;
        }
    }
}
