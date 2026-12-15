//! Chat-specific semantic keybinding actions, 3-layer preset/file resolution, and chord tracking.

mod presets;
#[cfg(test)]
mod tests;

use std::str::FromStr;

use kerm_tui::{CommonKeymap, Keymap, KeymapFile, KeymapPreset};

use self::presets::{
    build_composer_defaults, build_messages_defaults, build_sidebar_defaults, chat_global_defaults,
    chat_modals_defaults, common_to_chat_composer, map_overrides, nav_to_messages, nav_to_sidebar,
};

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
}

impl_chat_action_names!(
    ChatGlobalAction,
    [
        (QuickSwitcher, "quick_switcher"),
        (Search, "search"),
        (OpenThreads, "open_threads"),
        (PrevChannel, "prev_channel"),
        (NextChannel, "next_channel"),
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

/// Resolved keybinding tables for `kerm-chat` across all 3 cascade layers:
/// 1. Built-in [`KeymapPreset`] (`default`, `vim`, `vscode`)
/// 2. Shared `[common.*]` overrides from `keymap.toml`
/// 3. App-specific `[chat.*]` overrides from `keymap.toml`
#[derive(Debug, Clone)]
pub(crate) struct ChatKeymap {
    pub(crate) preset: KeymapPreset,
    pub(crate) common: CommonKeymap,
    pub(crate) global: Keymap<ChatGlobalAction>,
    pub(crate) sidebar: Keymap<ChatSidebarAction>,
    pub(crate) messages: Keymap<ChatMessagesAction>,
    pub(crate) composer: Keymap<ChatComposerAction>,
    pub(crate) modals: Keymap<ChatModalAction>,
}

impl Default for ChatKeymap {
    fn default() -> Self {
        Self::from_preset(KeymapPreset::default())
    }
}

impl ChatKeymap {
    /// Builds a [`ChatKeymap`] directly from `preset` with no user file overrides.
    #[must_use]
    pub(crate) fn from_preset(preset: KeymapPreset) -> Self {
        Self::load(preset, &KeymapFile::default())
    }

    /// Builds a [`ChatKeymap`] from `preset` layered with `[common.*]` and `[chat.*]` overrides.
    #[must_use]
    pub(crate) fn load(preset: KeymapPreset, file: &KeymapFile) -> Self {
        let common = CommonKeymap::load(preset, file);
        let common_nav = file.common_nav_overrides();
        let common_composer = file.common_composer_overrides();

        let mut global = Keymap::from_defaults(chat_global_defaults(preset));
        global.apply_overrides(&file.typed_section_overrides(
            "chat",
            "global",
            ChatGlobalAction::parse_name,
        ));

        let mut sidebar = build_sidebar_defaults(preset);
        sidebar.apply_overrides(&map_overrides(&common_nav, nav_to_sidebar));
        sidebar.apply_overrides(&file.typed_section_overrides(
            "chat",
            "sidebar",
            ChatSidebarAction::parse_name,
        ));

        let mut messages = build_messages_defaults(preset);
        messages.apply_overrides(&map_overrides(&common_nav, nav_to_messages));
        messages.apply_overrides(&file.typed_section_overrides(
            "chat",
            "messages",
            ChatMessagesAction::parse_name,
        ));

        let mut composer = build_composer_defaults(preset);
        composer.apply_overrides(&map_overrides(&common_composer, |a| {
            Some(common_to_chat_composer(a))
        }));
        composer.apply_overrides(&file.typed_section_overrides(
            "chat",
            "composer",
            ChatComposerAction::parse_name,
        ));

        let mut modals = Keymap::from_defaults(chat_modals_defaults());
        modals.apply_overrides(&file.typed_section_overrides(
            "chat",
            "modals",
            ChatModalAction::parse_name,
        ));

        Self {
            preset,
            common,
            global,
            sidebar,
            messages,
            composer,
            modals,
        }
    }

    /// Returns the formatted pending chord prefix from any active keymap table, if any.
    #[must_use]
    pub(crate) fn pending_prefix(&self) -> Option<String> {
        self.messages
            .pending_prefix()
            .or_else(|| self.sidebar.pending_prefix())
            .or_else(|| self.composer.pending_prefix())
            .or_else(|| self.modals.pending_prefix())
            .or_else(|| self.global.pending_prefix())
            .or_else(|| self.common.nav.pending_prefix())
            .or_else(|| self.common.global.pending_prefix())
            .or_else(|| self.common.composer.pending_prefix())
            .or_else(|| self.common.modal.pending_prefix())
    }

    /// Clears any in-progress multi-key chord state across all chat and common keymaps.
    pub(crate) fn reset_pending(&mut self) {
        if self.pending_prefix().is_some() {
            self.common.reset_pending();
            self.global.reset_pending();
            self.sidebar.reset_pending();
            self.messages.reset_pending();
            self.composer.reset_pending();
            self.modals.reset_pending();
        }
    }
}
