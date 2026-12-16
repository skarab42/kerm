//! Semantic action enums and `snake_case` TOML name mappings for `kerm-chat`.

use std::str::FromStr;

macro_rules! impl_chat_action_names {
    ($ty:ty, [$(($variant:ident, $name:literal)),+ $(,)?]) => {
        impl $ty {
            const NAMES: &[(Self, &str)] = &[$( (Self::$variant, $name) ),+];

            /// Parses a `snake_case` action name from `keymap.toml`.
            #[must_use]
            pub(crate) fn parse_name(raw: &str) -> Option<Self> {
                let needle = raw.trim();
                Self::NAMES
                    .iter()
                    .find_map(|&(action, name)| (name == needle).then_some(action))
            }
        }

        impl FromStr for $ty {
            type Err = ();

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Self::parse_name(s).ok_or(())
            }
        }
    };
}

/// Global chat shortcuts (`[chat.global]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ChatGlobalAction {
    /// Open the quick channel/DM switcher modal.
    QuickSwitcher,
    /// Open the global search & saved posts modal.
    Search,
    /// Open the dedicated Threads view (`All` / `Unread`).
    OpenThreads,
    /// Switch to the previous channel in the sidebar.
    PrevChannel,
    /// Switch to the next channel in the sidebar.
    NextChannel,
    /// Directly focus the channel sidebar pane.
    FocusSidebar,
    /// Directly focus the main messages pane (or Threads list / narrow thread messages).
    FocusMessages,
    /// Directly focus the main message composer (or narrow thread composer).
    FocusComposer,
    /// Directly focus the open thread messages pane (no-op when no thread is open).
    FocusThreadMessages,
    /// Directly focus the open thread reply composer (no-op when no thread is open).
    FocusThreadComposer,
}

impl_chat_action_names!(
    ChatGlobalAction,
    [
        (QuickSwitcher, "quick_switcher"),
        (Search, "search"),
        (OpenThreads, "open_threads"),
        (PrevChannel, "prev_channel"),
        (NextChannel, "next_channel"),
        (FocusSidebar, "focus_sidebar"),
        (FocusMessages, "focus_messages"),
        (FocusComposer, "focus_composer"),
        (FocusThreadMessages, "focus_thread_messages"),
        (FocusThreadComposer, "focus_thread_composer"),
    ]
);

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
    /// Delete the selected draft entry.
    DeleteDraft,
    /// Open the workspace search modal from the sidebar.
    SearchLocal,
    /// Jump directly to the active message composer.
    FocusComposer,
}

impl_chat_action_names!(
    ChatSidebarAction,
    [
        (MoveUp, "move_up"),
        (MoveDown, "move_down"),
        (MoveLeft, "move_left"),
        (MoveRight, "move_right"),
        (JumpTop, "jump_top"),
        (JumpBottom, "jump_bottom"),
        (Confirm, "confirm"),
        (ToggleSection, "toggle_section"),
        (Mute, "mute"),
        (DeleteDraft, "delete_draft"),
        (SearchLocal, "search_local"),
        (FocusComposer, "focus_composer"),
    ]
);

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
    /// Delete the selected own message (with confirmation).
    Delete,
    /// Open the emoji reaction picker for the selected message.
    React,
    /// Copy the selected message text to clipboard.
    Copy,
    /// Toggle saved/bookmarked status on the selected message.
    Bookmark,
    /// Preview attached image or text media in-TUI.
    PreviewMedia,
    /// Open attached file or link externally in the OS default app.
    OpenMedia,
    /// Save attached file to disk.
    SaveMedia,
    /// Open the workspace search modal from the message stream.
    SearchLocal,
    /// Jump directly to the message composer (or thread composer inside a thread).
    FocusComposer,
}

impl_chat_action_names!(
    ChatMessagesAction,
    [
        (MoveUp, "move_up"),
        (MoveDown, "move_down"),
        (MoveLeft, "move_left"),
        (MoveRight, "move_right"),
        (PageUp, "page_up"),
        (PageDown, "page_down"),
        (HalfPageUp, "half_page_up"),
        (HalfPageDown, "half_page_down"),
        (JumpTop, "jump_top"),
        (JumpBottom, "jump_bottom"),
        (Confirm, "confirm"),
        (OpenThread, "open_thread"),
        (JumpPermalink, "jump_permalink"),
        (Edit, "edit"),
        (Delete, "delete"),
        (React, "react"),
        (Copy, "copy"),
        (Bookmark, "bookmark"),
        (PreviewMedia, "preview_media"),
        (OpenMedia, "open_media"),
        (SaveMedia, "save_media"),
        (SearchLocal, "search_local"),
        (FocusComposer, "focus_composer"),
    ]
);

/// Main & thread composer actions (`[chat.composer]`, inheriting `[common.composer]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ChatComposerAction {
    /// Submit the composer message or slash command.
    Send,
    /// Insert a literal newline in the composer.
    Newline,
    /// Clear the composer buffer.
    ClearInput,
    /// Recall the previous input-history entry.
    HistoryPrev,
    /// Recall the next input-history entry.
    HistoryNext,
    /// Edit the latest own message in the active channel.
    EditLastPost,
    /// Paste an image attachment from the OS clipboard.
    PasteAttachment,
}

impl_chat_action_names!(
    ChatComposerAction,
    [
        (Send, "send"),
        (Newline, "newline"),
        (ClearInput, "clear_input"),
        (HistoryPrev, "history_prev"),
        (HistoryNext, "history_next"),
        (EditLastPost, "edit_last_post"),
        (PasteAttachment, "paste_attachment"),
    ]
);

/// Chat-specific modal actions (`[chat.modals]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ChatModalAction {
    /// Clear the active custom status inside the status picker modal.
    ClearCustomStatus,
    /// Unsave (unbookmark) the highlighted post on the Search modal's Saved tab.
    UnsavePost,
}

impl_chat_action_names!(
    ChatModalAction,
    [
        (ClearCustomStatus, "clear_custom_status"),
        (UnsavePost, "unsave_post"),
    ]
);
