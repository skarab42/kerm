//! Modal overlay, picker, confirmation, and media preview state types.

use kerm_chat_api::models::{channel::Channel, user::PresenceState};
pub(crate) use kerm_tui::{
    KeymapPickerState, NotifySettingsState, ThemePickerState, UpdateModalState, WhatsNewModalState,
};
use uuid::Uuid;

#[cfg(test)]
pub(crate) use super::search_modal::SEARCH_DEBOUNCE_TICKS;
pub(crate) use super::{
    media_preview::{MediaPreviewContent, MediaPreviewState, PreviewSource},
    search_modal::{SearchModalState, SearchTab},
};

/// Interactive confirmation state for deleting an own post (`d`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DeleteConfirmState {
    pub(crate) post_id: Uuid,
    pub(crate) channel_id: Uuid,
    pub(crate) preview: String,
}

/// Interactive confirmation state for marking all unread channels and threads as read (`Alt+Esc`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MarkAllReadConfirmState {
    pub(crate) channel_ids: Vec<Uuid>,
    pub(crate) include_threads: bool,
}

/// Interactive filterable emoji reaction picker state (`r` on a selected message).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReactionPickerState {
    pub(crate) post_id: Uuid,
    pub(crate) query: String,
    pub(crate) selected: usize,
}

/// Interactive state for viewing who acknowledged a message (`A` on a selected post).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AckDetailsModalState {
    pub(crate) post_id: Uuid,
    pub(crate) selected: usize,
}

/// Interactive state for viewing a post's Markdown RHS info card (`C` on a selected post).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InfoCardModalState {
    pub(crate) request_id: u64,
    pub(crate) post_id: Uuid,
    pub(crate) author: String,
    pub(crate) create_at: u64,
    pub(crate) raw_markdown: String,
    pub(crate) scroll: u16,
    pub(crate) scroll_x: u16,
    pub(crate) text_cache: super::MediaPreviewTextCache,
}

/// Active modal overlay rendered above the main chat workspace.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum Overlay {
    #[default]
    None,
    Help,
    QuickSwitcher(QuickSwitcherState),
    BrowseChannels(Box<super::BrowseChannelsModalState>),
    CreateChannel(Box<super::CreateChannelModalState>),
    ChannelEdit(Box<super::ChannelEditModalState>),
    ChannelArchiveConfirm(Box<super::ChannelArchiveConfirmState>),
    ChannelPrivacyConfirm(Box<super::ChannelPrivacyConfirmState>),
    ConvertGm(Box<super::ConvertGmModalState>),
    ThemePicker(ThemePickerState),
    KeymapPicker(KeymapPickerState),
    StatusPicker(StatusPickerState),
    WorkspacePicker(WorkspacePickerState),
    DeleteConfirm(DeleteConfirmState),
    MarkAllReadConfirm(MarkAllReadConfirmState),
    BroadcastConfirm(Box<super::BroadcastConfirmState>),
    ReactionPicker(ReactionPickerState),
    MediaPreview(Box<MediaPreviewState>),
    InfoCard(Box<InfoCardModalState>),
    PostItemsPicker(Box<super::PostItemsPickerState>),
    Search(Box<SearchModalState>),
    NotifySettings(NotifySettingsState),
    ChannelNotify(Box<super::ChannelNotifyState>),
    MoveChannel(Box<super::MoveChannelModalState>),
    SidebarActions(Box<super::SidebarActionsModalState>),
    CategoryInput(Box<super::CategoryInputModalState>),
    CategoryDeleteConfirm(super::CategoryDeleteConfirmState),
    CategorySort(super::CategorySortModalState),
    CategoryMarkReadConfirm(super::CategoryMarkReadConfirmState),
    DmPicker(Box<super::DmPickerState>),
    ScheduleModal(Box<super::ScheduleModalState>),
    RemindPicker(Box<super::RemindPickerState>),
    RemindersModal(Box<super::RemindersModalState>),
    ForwardPost(Box<super::ForwardPostModalState>),
    MoveThread(Box<super::MoveThreadModalState>),
    EditHistory(Box<super::EditHistoryModalState>),
    PinnedPosts(Box<super::PinnedModalState>),
    AckDetails(AckDetailsModalState),
    PriorityPicker(super::PriorityPickerState),
    ChannelInfo(Box<super::ChannelInfoModalState>),
    Update(UpdateModalState),
    WhatsNew(WhatsNewModalState),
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

/// Clamps a list selection index into `0..len` (or `0` when empty).
pub(crate) const fn clamp_list_index(selected: &mut usize, len: usize) {
    if len == 0 {
        *selected = 0;
    } else if *selected >= len {
        *selected = len - 1;
    }
}

/// Interactive state for the `Ctrl+K` quick channel/DM switcher modal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct QuickSwitcherState {
    pub(crate) query: String,
    pub(crate) selected: usize,
    pub(crate) unjoined_channels: Vec<Channel>,
    pub(crate) loading_unjoined: bool,
    pub(crate) search_gen: u64,
}

impl super::AppState {
    /// Allocates a new monotonic request ID for media preview loads.
    pub(crate) const fn next_preview_request_id(&mut self) -> u64 {
        self.preview_request_id = self.preview_request_id.wrapping_add(1);
        self.preview_request_id
    }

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
            self.apply_theme_name(&picker.original);
        }
    }

    /// Consumes and clears the active modal overlay without reverting live theme previews,
    /// resetting transient scroll state and syncing composer focus.
    pub(crate) fn take_overlay(&mut self) -> Overlay {
        let previous = std::mem::take(&mut self.overlay);
        match &previous {
            Overlay::Help => self.help_scroll = 0,
            Overlay::DmPicker(_) => {
                self.next_dm_search_request_id();
            }
            Overlay::BrowseChannels(_) => {
                self.next_browse_channels_gen();
            }
            Overlay::QuickSwitcher(_) => {
                self.next_switcher_channels_gen();
            }
            Overlay::ForwardPost(_) => {
                self.next_forward_post_request_id();
            }
            Overlay::MoveThread(_) => {
                self.next_move_thread_request_id();
            }
            Overlay::EditHistory(_) => {
                self.next_edit_history_request_id();
            }
            _ => {}
        }
        self.keymap.reset_pending();
        self.sync_composer_focus();
        previous
    }
}
