//! Semantic action enums and `snake_case` TOML name mappings for `kerm-chat`.

use std::str::FromStr;

macro_rules! impl_chat_action_names {
    ($ty:ty, [$(($variant:ident, $name:literal, $desc:literal)),+ $(,)?]) => {
        impl $ty {
            /// All variants of this action enum in canonical scaffold order.
            pub(crate) const ALL: &[Self] = &[$( Self::$variant ),+];
            const NAMES: &[(Self, &str)] = &[$( (Self::$variant, $name) ),+];
            const DESCRIPTIONS: &[(Self, &str)] = &[$( (Self::$variant, $desc) ),+];

            /// Returns the canonical `snake_case` TOML key name for this action.
            #[must_use]
            pub(crate) fn as_str(self) -> &'static str {
                Self::NAMES
                    .iter()
                    .find_map(|&(action, name)| (action == self).then_some(name))
                    .unwrap_or("")
            }

            /// Returns a concise English description for custom keymap scaffold comments.
            #[must_use]
            pub(crate) fn description(self) -> &'static str {
                Self::DESCRIPTIONS
                    .iter()
                    .find_map(|&(action, desc)| (action == self).then_some(desc))
                    .unwrap_or("")
            }

            /// Parses a `snake_case` action name from a custom keymap `.toml` file.
            #[must_use]
            pub(crate) fn parse_name(raw: &str) -> Option<Self> {
                let needle = raw.trim();
                Self::NAMES
                    .iter()
                    .find_map(|&(action, name)| (name == needle).then_some(action))
            }
        }

        impl kerm_tui::ScaffoldAction for $ty {
            const ALL: &'static [Self] = Self::ALL;

            fn as_str(self) -> &'static str {
                Self::as_str(self)
            }

            fn description(self) -> &'static str {
                Self::description(self)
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
    /// Open the dedicated Drafts & Scheduled view (`Drafts` / `Scheduled`).
    OpenDrafts,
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
        (
            QuickSwitcher,
            "quick_switcher",
            "Open quick channel/DM switcher"
        ),
        (Search, "search", "Open workspace search & saved posts"),
        (OpenThreads, "open_threads", "Open dedicated Threads view"),
        (
            OpenDrafts,
            "open_drafts",
            "Open dedicated Drafts & Scheduled view"
        ),
        (PrevChannel, "prev_channel", "Switch to previous channel"),
        (NextChannel, "next_channel", "Switch to next channel"),
        (FocusSidebar, "focus_sidebar", "Focus sidebar pane"),
        (FocusMessages, "focus_messages", "Focus messages pane"),
        (FocusComposer, "focus_composer", "Focus message composer"),
        (
            FocusThreadMessages,
            "focus_thread_messages",
            "Focus open thread messages pane"
        ),
        (
            FocusThreadComposer,
            "focus_thread_composer",
            "Focus open thread reply composer"
        ),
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
    /// Open per-channel notification preferences for the selected channel.
    ChannelNotifications,
    /// Open the workspace search modal from the sidebar.
    SearchLocal,
    /// Jump directly to the active message composer.
    FocusComposer,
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
        (SearchLocal, "search_local", "Open workspace search"),
        (FocusComposer, "focus_composer", "Focus message composer"),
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
    /// Delete the selected own message (with confirmation).
    Delete,
    /// Open the emoji reaction picker for the selected message.
    React,
    /// Copy the selected message text to clipboard.
    Copy,
    /// Toggle saved/bookmarked status on the selected message.
    Bookmark,
    /// Open the reminder picker for the selected message.
    Remind,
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
        (Delete, "delete", "Delete selected own message"),
        (React, "react", "Add or toggle emoji reaction"),
        (Copy, "copy", "Copy selected message text"),
        (Bookmark, "bookmark", "Save or unsave selected message"),
        (Remind, "remind", "Set a reminder for the selected message"),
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
        (SearchLocal, "search_local", "Open workspace search"),
        (FocusComposer, "focus_composer", "Focus message composer"),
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
    /// Open the schedule time picker for the current composer message.
    ScheduleMessage,
}

impl_chat_action_names!(
    ChatComposerAction,
    [
        (Send, "send", "Submit message or slash command"),
        (Newline, "newline", "Insert literal newline"),
        (ClearInput, "clear_input", "Clear composer buffer"),
        (HistoryPrev, "history_prev", "Previous input history entry"),
        (HistoryNext, "history_next", "Next input history entry"),
        (EditLastPost, "edit_last_post", "Edit latest own message"),
        (
            PasteAttachment,
            "paste_attachment",
            "Paste clipboard image attachment"
        ),
        (
            ScheduleMessage,
            "schedule_message",
            "Schedule current message for later"
        ),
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
    ]
);
