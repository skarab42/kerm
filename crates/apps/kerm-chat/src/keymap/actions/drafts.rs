//! Dedicated Drafts & Scheduled view semantic keymap actions (`[chat.drafts]`).

use std::str::FromStr;

use super::impl_chat_action_names;

/// Dedicated Drafts & Scheduled view actions (`[chat.drafts]`, inheriting `[common.nav]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ChatDraftsAction {
    /// Move selection up by one row.
    MoveUp,
    /// Move selection down by one row.
    MoveDown,
    /// Toggle between the `Drafts` and `Scheduled` tabs.
    MoveLeft,
    /// Toggle between the `Drafts` and `Scheduled` tabs.
    MoveRight,
    /// Jump to the first row in the active tab.
    JumpTop,
    /// Jump to the last row in the active tab.
    JumpBottom,
    /// Open the selected draft or edit the selected scheduled post.
    Confirm,
    /// Edit the selected scheduled post in its target composer.
    Edit,
    /// Open the reschedule modal for the selected scheduled post.
    Reschedule,
    /// Send the selected scheduled post immediately.
    SendNow,
    /// Delete the selected draft or scheduled post.
    Delete,
    /// Open the selected draft or jump to the selected scheduled post's target channel.
    Open,
    /// Open the workspace search modal from the Drafts & Scheduled view.
    SearchLocal,
    /// Open the keybindings & commands help modal.
    OpenHelp,
}

impl_chat_action_names!(
    ChatDraftsAction,
    [
        (MoveUp, "move_up", "Move selection up"),
        (MoveDown, "move_down", "Move selection down"),
        (MoveLeft, "move_left", "Toggle Drafts / Scheduled tab"),
        (MoveRight, "move_right", "Toggle Drafts / Scheduled tab"),
        (JumpTop, "jump_top", "Jump to first item"),
        (JumpBottom, "jump_bottom", "Jump to last item"),
        (
            Confirm,
            "confirm",
            "Open selected draft or edit scheduled post"
        ),
        (Edit, "edit", "Edit selected scheduled post"),
        (
            Reschedule,
            "reschedule",
            "Reschedule selected scheduled post"
        ),
        (SendNow, "send_now", "Send selected scheduled post now"),
        (Delete, "delete", "Delete selected draft or scheduled post"),
        (
            Open,
            "open",
            "Open selected draft or jump to scheduled channel"
        ),
        (SearchLocal, "search_local", "Open workspace search"),
        (OpenHelp, "open_help", "Open keybindings & commands help"),
    ]
);
