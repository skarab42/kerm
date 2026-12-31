//! Message stream & thread stream semantic keymap actions (`[chat.messages]`).

use std::str::FromStr;

use super::impl_chat_action_names;

/// Message stream & thread stream actions (`[chat.messages]`, inheriting `[common.nav]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ChatMessagesAction {
    /// Select the previous (older) message.
    MoveUp,
    /// Select the next (newer) message.
    MoveDown,
    /// Move focus left (to sidebar or main messages).
    MoveLeft,
    /// Move focus right (to open thread pane).
    MoveRight,
    /// Horizontally scroll wide content (tables/code blocks) in the selected message to the left.
    ScrollLeft,
    /// Horizontally scroll wide content (tables/code blocks) in the selected message to the right.
    ScrollRight,
    /// Scroll up by a full viewport page.
    PageUp,
    /// Scroll down by a full viewport page.
    PageDown,
    /// Scroll up by half a viewport page.
    HalfPageUp,
    /// Scroll down by half a viewport page.
    HalfPageDown,
    /// Jump to the oldest loaded message at the top of the stream.
    JumpTop,
    /// Jump to the latest message at the bottom of the stream.
    JumpBottom,
    /// Open the thread for the selected message, or focus the thread composer when inside a thread.
    Confirm,
    /// Toggle (open or close) the thread pane for the selected message.
    OpenThread,
    /// Jump to the referenced permalink target on the selected message.
    JumpPermalink,
    /// Edit the selected own message.
    Edit,
    /// Open the Edit History modal for the selected edited message.
    EditHistory,
    /// Delete the selected own message (with confirmation).
    Delete,
    /// Open the emoji reaction picker for the selected message.
    React,
    /// Copy the selected message text to clipboard.
    Copy,
    /// Copy a fenced code block from the selected message to clipboard.
    CopyCode,
    /// Toggle saved/bookmarked status on the selected message.
    Bookmark,
    /// Toggle pinned status on the selected message.
    PinPost,
    /// Acknowledge or unacknowledge the selected message.
    AcknowledgePost,
    /// View who acknowledged the selected message.
    ViewAcknowledgements,
    /// Open the reminder picker for the selected message.
    Remind,
    /// Forward the selected message to another channel or DM.
    ForwardPost,
    /// Move the selected thread to another public or private channel.
    MoveThread,
    /// Mark the active channel or open thread unread starting from the selected message.
    MarkUnread,
    /// Copy the canonical kChat permalink URL of the selected message to clipboard.
    CopyPermalink,
    /// Copy the UUID of the selected message to clipboard.
    CopyPostId,
    /// Preview attached image or text media in-TUI.
    PreviewMedia,
    /// Open attached file or link externally in the OS default app.
    OpenMedia,
    /// Save attached file to disk.
    SaveMedia,
    /// Expand or collapse a long voice message transcript.
    ToggleTranscript,
    /// Open the post info card (`props.card`) modal for the selected message.
    ViewInfoCard,
    /// Open the workspace search modal from the message stream.
    SearchLocal,
    /// Jump directly to the message composer (or thread composer inside a thread).
    FocusComposer,
    /// Open the keybindings & commands help modal.
    OpenHelp,
}

impl_chat_action_names!(
    ChatMessagesAction,
    [
        (MoveUp, "move_up", "Select older message"),
        (MoveDown, "move_down", "Select newer message"),
        (MoveLeft, "move_left", "Focus pane to the left"),
        (MoveRight, "move_right", "Focus open thread pane"),
        (ScrollLeft, "scroll_left", "Scroll wide content left"),
        (ScrollRight, "scroll_right", "Scroll wide content right"),
        (PageUp, "page_up", "Scroll up one page"),
        (PageDown, "page_down", "Scroll down one page"),
        (HalfPageUp, "half_page_up", "Scroll up half a page"),
        (HalfPageDown, "half_page_down", "Scroll down half a page"),
        (JumpTop, "jump_top", "Jump to oldest loaded message"),
        (JumpBottom, "jump_bottom", "Jump to latest message"),
        (Confirm, "confirm", "Open thread or focus thread composer"),
        (OpenThread, "open_thread", "Toggle thread pane for message"),
        (
            JumpPermalink,
            "jump_permalink",
            "Jump to referenced permalink"
        ),
        (Edit, "edit", "Edit selected own message"),
        (
            EditHistory,
            "edit_history",
            "View edit history of selected message"
        ),
        (Delete, "delete", "Delete selected own message"),
        (React, "react", "Add or toggle emoji reaction"),
        (Copy, "copy", "Copy selected message text"),
        (
            CopyCode,
            "copy_code",
            "Copy fenced code block from selected message"
        ),
        (Bookmark, "bookmark", "Save or unsave selected message"),
        (PinPost, "pin_post", "Pin or unpin selected message"),
        (
            AcknowledgePost,
            "acknowledge_post",
            "Acknowledge or unacknowledge selected message"
        ),
        (
            ViewAcknowledgements,
            "view_acknowledgements",
            "View acknowledgements for selected message"
        ),
        (Remind, "remind", "Set a reminder for the selected message"),
        (ForwardPost, "forward_post", "Forward selected message"),
        (
            MoveThread,
            "move_thread",
            "Move selected thread to another channel"
        ),
        (
            MarkUnread,
            "mark_unread",
            "Mark channel or thread unread from message"
        ),
        (CopyPermalink, "copy_permalink", "Copy message permalink"),
        (CopyPostId, "copy_post_id", "Copy message ID"),
        (
            PreviewMedia,
            "preview_media",
            "Preview attached media in-TUI"
        ),
        (
            OpenMedia,
            "open_media",
            "Open attachment or link externally"
        ),
        (SaveMedia, "save_media", "Save attachment to disk"),
        (
            ToggleTranscript,
            "toggle_transcript",
            "Expand or collapse voice transcript"
        ),
        (ViewInfoCard, "view_info_card", "View post info card"),
        (SearchLocal, "search_local", "Open workspace search"),
        (FocusComposer, "focus_composer", "Focus message composer"),
        (OpenHelp, "open_help", "Open keybindings & commands help"),
    ]
);
