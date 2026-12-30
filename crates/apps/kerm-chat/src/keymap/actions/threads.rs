//! Dedicated Threads view semantic keymap actions (`[chat.threads]`).

use std::str::FromStr;

use super::impl_chat_action_names;

/// Dedicated Threads view actions (`[chat.threads]`, inheriting `[common.nav]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ChatThreadsAction {
    /// Move selection up by one thread.
    MoveUp,
    /// Move selection down by one thread.
    MoveDown,
    /// Toggle between `All` and `Unread` thread filters.
    MoveLeft,
    /// Toggle between `All` and `Unread` thread filters.
    MoveRight,
    /// Jump to the first thread in the list.
    JumpTop,
    /// Jump to the last thread in the list.
    JumpBottom,
    /// Open the selected thread inside the Threads view.
    Confirm,
    /// Open the selected thread in its parent channel.
    OpenInChannel,
    /// Mark the selected thread read or unread.
    ToggleRead,
    /// Mark all followed threads as read.
    MarkAllRead,
    /// Unfollow the selected thread.
    Unfollow,
    /// Copy the canonical kChat permalink URL of the selected thread.
    CopyPermalink,
    /// Jump directly to the contextual message composer.
    FocusComposer,
    /// Open the workspace search modal from the Threads view.
    SearchLocal,
    /// Open the keybindings & commands help modal.
    OpenHelp,
}

impl_chat_action_names!(
    ChatThreadsAction,
    [
        (MoveUp, "move_up", "Move selection up"),
        (MoveDown, "move_down", "Move selection down"),
        (MoveLeft, "move_left", "Toggle All / Unread filter"),
        (MoveRight, "move_right", "Toggle All / Unread filter"),
        (JumpTop, "jump_top", "Jump to first thread"),
        (JumpBottom, "jump_bottom", "Jump to last thread"),
        (Confirm, "confirm", "Open selected thread"),
        (
            OpenInChannel,
            "open_in_channel",
            "Open selected thread in its parent channel"
        ),
        (
            ToggleRead,
            "toggle_read",
            "Mark selected thread read or unread"
        ),
        (MarkAllRead, "mark_all_read", "Mark all threads as read"),
        (Unfollow, "unfollow", "Unfollow selected thread"),
        (
            CopyPermalink,
            "copy_permalink",
            "Copy selected thread permalink"
        ),
        (FocusComposer, "focus_composer", "Focus message composer"),
        (SearchLocal, "search_local", "Open workspace search"),
        (OpenHelp, "open_help", "Open keybindings & commands help"),
    ]
);
