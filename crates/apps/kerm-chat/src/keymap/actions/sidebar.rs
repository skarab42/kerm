//! Sidebar pane semantic keymap actions (`[chat.sidebar]`).

use std::str::FromStr;

use super::impl_chat_action_names;

/// Sidebar pane actions (`[chat.sidebar]`, inheriting `[common.nav]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ChatSidebarAction {
    /// Move selection up by one row.
    MoveUp,
    /// Move selection down by one row.
    MoveDown,
    /// Collapse the selected section or jump to its parent header.
    MoveLeft,
    /// Expand the selected section or move focus to the messages pane.
    MoveRight,
    /// Jump to the first selectable sidebar row.
    JumpTop,
    /// Jump to the last selectable sidebar row.
    JumpBottom,
    /// Open the selected channel, draft, or thread, or toggle a section header.
    Confirm,
    /// Toggle collapse state on the selected section header.
    ToggleSection,
    /// Mute or unmute the selected channel or custom category.
    Mute,
    /// Open per-channel notification preferences for the selected channel.
    ChannelNotifications,
    /// Hide/close the selected direct or group message from the sidebar.
    CloseConversation,
    /// Toggle favorite status on the selected channel.
    Favorite,
    /// Open the "Move to…" category picker for the selected channel.
    MoveChannel,
    /// Move or reorder the selected sidebar category or channel up.
    ReorderCategoryUp,
    /// Move or reorder the selected sidebar category or channel down.
    ReorderCategoryDown,
    /// Create a new custom sidebar category.
    CreateCategory,
    /// Rename the selected custom sidebar category.
    RenameCategory,
    /// Delete the selected custom sidebar category.
    DeleteCategory,
    /// Open the sort mode picker for the selected sidebar category.
    SortCategory,
    /// Mark all unread channels in the selected sidebar category/section as read.
    MarkCategoryRead,
    /// Toggle the optional top `UNREADS` sidebar section.
    ToggleUnreadsSection,
    /// Open the contextual Actions menu for the selected sidebar row.
    OpenActions,
    /// Open the workspace search modal from the sidebar.
    SearchLocal,
    /// Jump directly to the active message composer.
    FocusComposer,
    /// Open the keybindings & commands help modal.
    OpenHelp,
}

impl_chat_action_names!(
    ChatSidebarAction,
    [
        (MoveUp, "move_up", "Move selection up"),
        (MoveDown, "move_down", "Move selection down"),
        (MoveLeft, "move_left", "Collapse section or jump to header"),
        (MoveRight, "move_right", "Expand section or focus messages"),
        (JumpTop, "jump_top", "Jump to first sidebar row"),
        (JumpBottom, "jump_bottom", "Jump to last sidebar row"),
        (
            Confirm,
            "confirm",
            "Open selected channel or toggle section"
        ),
        (
            ToggleSection,
            "toggle_section",
            "Toggle selected section collapse"
        ),
        (Mute, "mute", "Mute or unmute selected channel/category"),
        (
            ChannelNotifications,
            "channel_notifications",
            "Open channel notification preferences"
        ),
        (
            CloseConversation,
            "close_conversation",
            "Hide/close selected DM or group message"
        ),
        (Favorite, "favorite", "Toggle favorite on selected channel"),
        (
            MoveChannel,
            "move_channel",
            "Move selected channel to another category"
        ),
        (
            ReorderCategoryUp,
            "reorder_category_up",
            "Move/reorder selected category or channel up"
        ),
        (
            ReorderCategoryDown,
            "reorder_category_down",
            "Move/reorder selected category or channel down"
        ),
        (
            CreateCategory,
            "create_category",
            "Create a new custom category"
        ),
        (
            RenameCategory,
            "rename_category",
            "Rename selected custom category"
        ),
        (
            DeleteCategory,
            "delete_category",
            "Delete selected custom category"
        ),
        (
            SortCategory,
            "sort_category",
            "Sort channels in selected category"
        ),
        (
            MarkCategoryRead,
            "mark_category_read",
            "Mark all unread channels in selected category as read"
        ),
        (
            ToggleUnreadsSection,
            "toggle_unreads_section",
            "Toggle top Unreads sidebar section"
        ),
        (
            OpenActions,
            "open_actions",
            "Open contextual actions menu for selected sidebar row"
        ),
        (SearchLocal, "search_local", "Open workspace search"),
        (FocusComposer, "focus_composer", "Focus message composer"),
        (OpenHelp, "open_help", "Open keybindings & commands help"),
    ]
);
