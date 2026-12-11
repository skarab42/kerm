//! Modal overlay, picker, confirmation, and media preview state types.

use kerm_chat_api::models::user::PresenceState;
pub(crate) use kerm_tui::{RgbaFrame, ThemePickerState};
use uuid::Uuid;

/// Interactive confirmation state for deleting an own post (`d`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DeleteConfirmState {
    pub(crate) post_id: Uuid,
    pub(crate) channel_id: Uuid,
    pub(crate) preview: String,
}

/// Interactive filterable emoji reaction picker state (`r` on a selected message).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReactionPickerState {
    pub(crate) post_id: Uuid,
    pub(crate) query: String,
    pub(crate) selected: usize,
}

/// Source for an asynchronous in-TUI media preview load (`v`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PreviewSource {
    /// Authenticated kChat attachment (`GET /api/v4/files/:fileId`).
    Attachment {
        file_id: String,
        filename: String,
        is_text: bool,
        is_markdown: bool,
    },
    /// Unauthenticated external HTTPS image (e.g. `OpenGraph` thumbnail).
    ExternalImage { url: String },
}

/// Decoded content displayed inside the centered media preview modal (`v`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MediaPreviewContent {
    Loading,
    Image {
        frames: Vec<RgbaFrame>,
        frame_idx: usize,
        width: u32,
        height: u32,
    },
    Text {
        raw: String,
        scroll: u16,
        is_markdown: bool,
    },
    Error(String),
}

/// Active state of the in-TUI media preview modal (`v`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MediaPreviewState {
    pub(crate) request_id: u64,
    pub(crate) title: String,
    pub(crate) subtitle: String,
    pub(crate) content: MediaPreviewContent,
    pub(crate) open_file: Option<(String, String)>,
    pub(crate) open_url: Option<String>,
}

/// Active modal overlay rendered above the main chat workspace.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum Overlay {
    #[default]
    None,
    Help,
    QuickSwitcher(QuickSwitcherState),
    ThemePicker(ThemePickerState),
    StatusPicker(StatusPickerState),
    WorkspacePicker(WorkspacePickerState),
    DeleteConfirm(DeleteConfirmState),
    ReactionPicker(ReactionPickerState),
    MediaPreview(Box<MediaPreviewState>),
}

/// Interactive state for the `/ws` workspace modal picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WorkspacePickerState {
    pub(crate) selected: usize,
}

/// Interactive state for the `/status` presence modal picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StatusPickerState {
    pub(crate) selected: usize,
}

impl StatusPickerState {
    /// Opens the picker highlighting the user's current presence state.
    #[must_use]
    pub(crate) fn open(current: Option<&PresenceState>) -> Self {
        let selected = current
            .and_then(|cur| PresenceState::STANDARD.iter().position(|s| s == cur))
            .unwrap_or(0);
        Self { selected }
    }
}

/// Interactive state for the `Ctrl+K` quick channel/DM switcher modal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct QuickSwitcherState {
    pub(crate) query: String,
    pub(crate) selected: usize,
}

impl super::AppState {
    /// Opens a modal overlay, resetting transient scroll state and syncing composer focus.
    pub(crate) fn open_overlay(&mut self, overlay: Overlay) {
        if matches!(overlay, Overlay::Help) {
            self.help_scroll = 0;
        }
        self.overlay = overlay;
        self.sync_composer_focus();
    }

    /// Dismisses the active modal overlay, reverting live theme previews, resetting transient
    /// scroll state, and syncing composer focus.
    pub(crate) fn dismiss_overlay(&mut self) {
        if let Overlay::ThemePicker(picker) = self.take_overlay() {
            self.apply_theme(picker.original);
        }
    }

    /// Consumes and clears the active modal overlay without reverting live theme previews,
    /// resetting transient scroll state and syncing composer focus.
    pub(crate) fn take_overlay(&mut self) -> Overlay {
        let previous = std::mem::take(&mut self.overlay);
        if matches!(previous, Overlay::Help) {
            self.help_scroll = 0;
        }
        self.sync_composer_focus();
        previous
    }
}
