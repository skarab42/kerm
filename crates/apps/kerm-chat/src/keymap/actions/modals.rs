//! Chat-specific modal semantic keymap actions (`[chat.modals]`, `[chat.pinned]`,
//! `[chat.reminders]`, `[chat.channel_info]`, `[chat.edit_history]`).

use std::str::FromStr;

use super::impl_chat_action_names;

/// Shared chat-specific modal actions (`[chat.modals]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ChatModalAction {
    /// Clear the active custom status inside the status picker modal.
    ClearCustomStatus,
    /// Unsave (unbookmark) the highlighted post on the Search modal's Saved tab.
    UnsavePost,
    /// Toggle hiding already-joined channels in the Browse Channels modal.
    ToggleHideJoined,
    /// Open the highlighted file externally in Search Files or Channel Info Files.
    FileOpen,
    /// Jump to the parent post of the highlighted file in Search Files or Channel Info Files.
    FileJumpToPost,
    /// Toggle acknowledgement for the inspected post inside the Acknowledgements Detail modal.
    AckToggle,
}

impl_chat_action_names!(
    ChatModalAction,
    [
        (
            ClearCustomStatus,
            "clear_custom_status",
            "Clear active custom status"
        ),
        (
            UnsavePost,
            "unsave_post",
            "Unsave highlighted post in Saved tab"
        ),
        (
            ToggleHideJoined,
            "toggle_hide_joined",
            "Toggle hiding joined channels in Browse Channels"
        ),
        (FileOpen, "file_open", "Open highlighted file externally"),
        (
            FileJumpToPost,
            "file_jump_to_post",
            "Jump to highlighted file's parent post"
        ),
        (
            AckToggle,
            "ack_toggle",
            "Toggle acknowledgement in Acknowledgements modal"
        ),
    ]
);

/// Pinned Posts modal actions (`[chat.pinned]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ChatPinnedAction {
    /// Jump to the highlighted pinned post.
    Jump,
    /// Unpin the highlighted pinned post.
    Unpin,
}

impl_chat_action_names!(
    ChatPinnedAction,
    [
        (Jump, "jump", "Jump to highlighted pinned post"),
        (Unpin, "unpin", "Unpin highlighted pinned post"),
    ]
);

/// Reminders modal actions (`[chat.reminders]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ChatRemindersAction {
    /// Jump to the highlighted reminder's post.
    Open,
    /// Delete/cancel the highlighted reminder.
    Delete,
}

impl_chat_action_names!(
    ChatRemindersAction,
    [
        (Open, "open", "Jump to highlighted reminder's post"),
        (Delete, "delete", "Delete highlighted reminder"),
    ]
);

/// Channel Info & Members modal actions (`[chat.channel_info]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ChatChannelInfoAction {
    /// Save the highlighted file on the Files tab.
    FileSave,
    /// Focus the member filter input on the Members tab.
    MembersFilter,
    /// Open the Add Member picker on the Members tab.
    MembersAdd,
    /// Toggle channel admin role for the highlighted member on the Members tab.
    MembersToggleAdmin,
    /// Remove the highlighted member (or cancel pending confirm) on the Members tab.
    MembersRemove,
}

impl_chat_action_names!(
    ChatChannelInfoAction,
    [
        (FileSave, "file_save", "Save highlighted file on Files tab"),
        (
            MembersFilter,
            "members_filter",
            "Filter members on Members tab"
        ),
        (MembersAdd, "members_add", "Add member on Members tab"),
        (
            MembersToggleAdmin,
            "members_toggle_admin",
            "Toggle channel admin role for highlighted member"
        ),
        (
            MembersRemove,
            "members_remove",
            "Remove highlighted member on Members tab"
        ),
    ]
);

/// Post Edit History modal actions (`[chat.edit_history]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ChatEditHistoryAction {
    /// Toggle between Diff and Full preview modes.
    ToggleDiff,
    /// Begin inline restore confirmation for the highlighted revision.
    Restore,
}

impl_chat_action_names!(
    ChatEditHistoryAction,
    [
        (ToggleDiff, "toggle_diff", "Toggle Diff / Full preview mode"),
        (Restore, "restore", "Restore highlighted revision"),
    ]
);
