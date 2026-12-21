//! Chat-specific semantic keybinding actions, 3-layer preset/file resolution, and chord tracking.

mod actions;
mod presets;
#[cfg(test)]
mod tests;

use crossterm::event::KeyEvent;
use kerm_tui::{
    CommonKeymap, DispatchOutcome, Keymap, KeymapFile, KeymapPreset, define_scaffold_sections,
};

pub(crate) use self::actions::{
    ChatComposerAction, ChatGlobalAction, ChatMessagesAction, ChatModalAction, ChatSidebarAction,
};
use self::presets::{
    build_composer_defaults, build_global_defaults, build_messages_defaults,
    build_sidebar_defaults, chat_modals_defaults, common_to_chat_composer, map_overrides,
    nav_to_messages, nav_to_sidebar,
};

/// Resolved keybinding tables for `kerm-chat` across all 3 cascade layers:
/// 1. Built-in [`KeymapPreset`] (`default`, `vim`, `vscode`)
/// 2. Shared `[common.*]` overrides from a custom keymap file
/// 3. App-specific `[chat.*]` overrides from a custom keymap file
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

        let mut global = build_global_defaults(preset);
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

    define_scaffold_sections!(
        pub(crate) fn scaffold_sections,
        "chat",
        Self::from_preset,
        [
            ("global", None, global),
            (
                "sidebar",
                Some("Inherits [common.nav]; overrides here apply only to the sidebar."),
                sidebar
            ),
            (
                "messages",
                Some("Inherits [common.nav]; overrides here apply only to message streams."),
                messages
            ),
            (
                "composer",
                Some("Inherits [common.composer]; overrides here apply only to chat composers."),
                composer
            ),
            ("modals", None, modals),
        ]
    );

    /// Checks whether `key` toggles the `/help` modal closed via `ToggleHelp` or pane `OpenHelp`.
    ///
    /// Returns `Some(true)` to close the modal, `Some(false)` when a `ToggleHelp` chord is pending
    /// (swallowing the key), or `None` when `key` should fall through to standard modal handling.
    pub(crate) fn dispatch_help_toggle(&mut self, key: KeyEvent) -> Option<bool> {
        match self.global.dispatch(key) {
            DispatchOutcome::Matched(ChatGlobalAction::ToggleHelp) => return Some(true),
            DispatchOutcome::Pending(_) => return Some(false),
            DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => {}
        }
        let sidebar_hit = matches!(
            self.sidebar.dispatch(key),
            DispatchOutcome::Matched(ChatSidebarAction::OpenHelp)
        );
        self.sidebar.reset_pending();
        if sidebar_hit {
            return Some(true);
        }
        let messages_hit = matches!(
            self.messages.dispatch(key),
            DispatchOutcome::Matched(ChatMessagesAction::OpenHelp)
        );
        self.messages.reset_pending();
        messages_hit.then_some(true)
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
