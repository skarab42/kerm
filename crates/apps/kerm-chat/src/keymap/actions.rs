//! Semantic action enums and `snake_case` TOML name mappings for `kerm-chat`.

mod messages;
mod sidebar;

use std::str::FromStr;

pub(crate) use self::{messages::ChatMessagesAction, sidebar::ChatSidebarAction};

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
    /// Open the global search modal on the Recent Mentions tab.
    OpenMentions,
    /// Open the dedicated Threads view (`All` / `Unread`).
    OpenThreads,
    /// Open the dedicated Drafts & Scheduled view (`Drafts` / `Scheduled`).
    OpenDrafts,
    /// Open the channel Pinned Posts modal.
    OpenPinned,
    /// Toggle the Channel Info & Members panel.
    ToggleChannelInfo,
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
        (OpenMentions, "open_mentions", "Open recent mentions"),
        (OpenThreads, "open_threads", "Open dedicated Threads view"),
        (
            OpenDrafts,
            "open_drafts",
            "Open dedicated Drafts & Scheduled view"
        ),
        (OpenPinned, "open_pinned", "Open channel Pinned Posts modal"),
        (
            ToggleChannelInfo,
            "toggle_channel_info",
            "Toggle Channel Info & Members panel"
        ),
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
    /// Open the message priority picker for the current composer message.
    MessagePriority,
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
        (
            MessagePriority,
            "message_priority",
            "Set composer message priority (Important/Urgent)"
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
