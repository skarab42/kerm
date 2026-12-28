//! Move Thread modal state (`W` on a selected message or thread post).

use uuid::Uuid;

/// Interactive state for `Overlay::MoveThread`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MoveThreadModalState {
    pub(crate) request_id: u64,
    pub(crate) root_post_id: Uuid,
    pub(crate) source_channel_id: Uuid,
    pub(crate) source_channel_label: String,
    pub(crate) preview_body: String,
    pub(crate) query: String,
    pub(crate) selected: usize,
    pub(crate) submitting: bool,
    pub(crate) error: Option<String>,
}

impl MoveThreadModalState {
    /// Opens a fresh Move Thread modal for `root_post_id` in `source_channel_id`.
    #[must_use]
    pub(crate) const fn open(
        request_id: u64,
        root_post_id: Uuid,
        source_channel_id: Uuid,
        source_channel_label: String,
        preview_body: String,
    ) -> Self {
        Self {
            request_id,
            root_post_id,
            source_channel_id,
            source_channel_label,
            preview_body,
            query: String::new(),
            selected: 0,
            submitting: false,
            error: None,
        }
    }
}
