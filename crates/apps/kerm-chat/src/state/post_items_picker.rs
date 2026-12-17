//! State types for the multi-item post picker modal (`o`, `s`, `g`).

use kerm_chat_api::models::post::{FileInfo, PermalinkEmbed};
use kerm_chat_core::attachments::OpenableItem;

/// Action performed when confirming an item in [`PostItemsPickerState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PostItemAction {
    Open,
    Save,
    JumpPermalink,
}

/// Selectable entry inside the post items picker modal.
#[derive(Debug, Clone)]
pub(crate) enum PostPickerItem {
    File(FileInfo),
    Link { label: Option<String>, url: String },
    Permalink(Box<PermalinkEmbed>),
}

impl From<OpenableItem> for PostPickerItem {
    fn from(item: OpenableItem) -> Self {
        match item {
            OpenableItem::File(file) => Self::File(file),
            OpenableItem::Link { label, url } => Self::Link { label, url },
        }
    }
}

impl PartialEq for PostPickerItem {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::File(lhs), Self::File(rhs)) => lhs == rhs,
            (
                Self::Link {
                    label: lhs_label,
                    url: lhs_url,
                },
                Self::Link {
                    label: rhs_label,
                    url: rhs_url,
                },
            ) => lhs_label == rhs_label && lhs_url == rhs_url,
            (Self::Permalink(lhs), Self::Permalink(rhs)) => {
                lhs.post_id == rhs.post_id
                    && lhs.channel_id == rhs.channel_id
                    && lhs.channel_display_name == rhs.channel_display_name
                    && lhs.post.message == rhs.post.message
                    && lhs.post.delete_at == rhs.post.delete_at
            }
            _ => false,
        }
    }
}

impl Eq for PostPickerItem {}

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
