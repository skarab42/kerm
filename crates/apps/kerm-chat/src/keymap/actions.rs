//! Semantic action enums and `snake_case` TOML name mappings for `kerm-chat`.

mod messages;

use std::str::FromStr;

pub(crate) use self::messages::ChatMessagesAction;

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

use impl_chat_action_names;

/// Global chat shortcuts (`[chat.global]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ChatGlobalAction {
    /// Open the quick channel/DM switcher modal.
    QuickSwitcher,
    /// Open the Direct Message user picker modal.
    OpenDmPicker,
    /// Open the global search & saved posts modal.
    Search,
    /// Open the dedicated Threads view (`All` / `Unread`).
    OpenThreads,
    /// Open the dedicated Drafts & Scheduled view (`Drafts` / `Scheduled`).
    OpenDrafts,
    /// Open the channel Pinned Posts modal.
    OpenPinned,
    /// Toggle the keyboard shortcuts & slash commands help modal.
    ToggleHelp,
    /// Switch to the previous channel in the sidebar.
    PrevChannel,
    /// Switch to the next channel in the sidebar.
    NextChannel,
    /// Switch to the previous unread channel in the sidebar.
    PrevUnreadChannel,
    /// Switch to the next unread channel in the sidebar.
    NextUnreadChannel,
    /// Toggle the unread-only sidebar channel filter.
    ToggleUnreadFilter,
    /// Mark all unread channels and threads as read (with confirmation).
    MarkAllRead,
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
        (
            OpenDmPicker,
            "open_dm_picker",
            "Open Direct Message user picker"
        ),
        (Search, "search", "Open workspace search & saved posts"),
        (OpenThreads, "open_threads", "Open dedicated Threads view"),
        (
            OpenDrafts,
            "open_drafts",
            "Open dedicated Drafts & Scheduled view"
        ),
        (OpenPinned, "open_pinned", "Open channel Pinned Posts modal"),
        (
            ToggleHelp,
            "toggle_help",
            "Toggle keybindings & commands help modal"
        ),
        (PrevChannel, "prev_channel", "Switch to previous channel"),
        (NextChannel, "next_channel", "Switch to next channel"),
        (
            PrevUnreadChannel,
            "prev_unread_channel",
            "Switch to previous unread channel"
        ),
        (
            NextUnreadChannel,
            "next_unread_channel",
            "Switch to next unread channel"
        ),
        (
            ToggleUnreadFilter,
            "toggle_unread_filter",
            "Toggle unread-only sidebar filter"
        ),
        (
            MarkAllRead,
            "mark_all_read",
            "Mark all channels and threads as read"
        ),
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
    /// Toggle favorite status on the selected channel.
    Favorite,
    /// Open the "Move to…" category picker for the selected channel.
    MoveChannel,
    /// Move the selected sidebar category header up in display order.
    ReorderCategoryUp,
    /// Move the selected sidebar category header down in display order.
    ReorderCategoryDown,
    /// Create a new custom sidebar category.
    CreateCategory,
    /// Rename the selected custom sidebar category.
    RenameCategory,
    /// Delete the selected custom sidebar category.
    DeleteCategory,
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
        (Favorite, "favorite", "Toggle favorite on selected channel"),
        (
            MoveChannel,
            "move_channel",
            "Move selected channel to another category"
        ),
        (
            ReorderCategoryUp,
            "reorder_category_up",
            "Move selected category up"
        ),
        (
            ReorderCategoryDown,
            "reorder_category_down",
            "Move selected category down"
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
        (SearchLocal, "search_local", "Open workspace search"),
        (FocusComposer, "focus_composer", "Focus message composer"),
        (OpenHelp, "open_help", "Open keybindings & commands help"),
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
