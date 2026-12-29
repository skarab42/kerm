//! Chat-specific semantic keybinding actions, 3-layer preset/file resolution, and chord tracking.

mod actions;
mod presets;
#[cfg(test)]
mod tests;

use kerm_tui::{
    CommonKeymap, DispatchOutcome, Keymap, KeymapFile, KeymapPreset, define_scaffold_sections,
    event::KeyEvent,
};

pub(crate) use self::actions::{
    ChatComposerAction, ChatDraftsAction, ChatGlobalAction, ChatMessagesAction, ChatModalAction,
    ChatSidebarAction, ChatThreadsAction,
};
use self::presets::{
    build_composer_defaults, build_drafts_defaults, build_global_defaults, build_messages_defaults,
    build_sidebar_defaults, build_threads_defaults, chat_modals_defaults, common_to_chat_composer,
    map_overrides, nav_to_drafts, nav_to_messages, nav_to_sidebar, nav_to_threads,
};

/// Resolved keybinding tables for `kerm-chat` across all 3 cascade layers:
/// 1. Built-in [`KeymapPreset`] (`default`, `vim`)
/// 2. Shared `[common.*]` overrides from a custom keymap file
/// 3. App-specific `[chat.*]` overrides from a custom keymap file
#[derive(Debug, Clone)]
pub(crate) struct ChatKeymap {
    pub(crate) preset: KeymapPreset,
    pub(crate) common: CommonKeymap,
    pub(crate) global: Keymap<ChatGlobalAction>,
    pub(crate) sidebar: Keymap<ChatSidebarAction>,
    pub(crate) messages: Keymap<ChatMessagesAction>,
    pub(crate) threads: Keymap<ChatThreadsAction>,
    pub(crate) drafts: Keymap<ChatDraftsAction>,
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
        let nav = file.common_nav_overrides();
        let comp = file.common_composer_overrides();

        Self {
            preset,
            common,
            global: load_section(
                build_global_defaults(preset),
                file,
                "global",
                ChatGlobalAction::parse_name,
            ),
            sidebar: load_inherited_section(
                build_sidebar_defaults(preset),
                (&nav, nav_to_sidebar),
                file,
                ("sidebar", ChatSidebarAction::parse_name),
            ),
            messages: load_inherited_section(
                build_messages_defaults(preset),
                (&nav, nav_to_messages),
                file,
                ("messages", ChatMessagesAction::parse_name),
            ),
            threads: load_inherited_section(
                build_threads_defaults(preset),
                (&nav, nav_to_threads),
                file,
                ("threads", ChatThreadsAction::parse_name),
            ),
            drafts: load_inherited_section(
                build_drafts_defaults(preset),
                (&nav, nav_to_drafts),
                file,
                ("drafts", ChatDraftsAction::parse_name),
            ),
            composer: load_inherited_section(
                build_composer_defaults(preset),
                (&comp, |a| Some(common_to_chat_composer(a))),
                file,
                ("composer", ChatComposerAction::parse_name),
            ),
            modals: load_section(
                Keymap::from_defaults(chat_modals_defaults()),
                file,
                "modals",
                ChatModalAction::parse_name,
            ),
        }
    }

    /// Returns the formatted pending chord prefix from any active keymap table, if any.
    #[must_use]
    pub(crate) fn pending_prefix(&self) -> Option<String> {
        self.messages
            .pending_prefix()
            .or_else(|| self.sidebar.pending_prefix())
            .or_else(|| self.threads.pending_prefix())
            .or_else(|| self.drafts.pending_prefix())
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
                "threads",
                Some("Inherits [common.nav]; overrides here apply only to the Threads view."),
                threads
            ),
            (
                "drafts",
                Some("Inherits [common.nav]; overrides here apply only to the Drafts & Scheduled view."),
                drafts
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
        if messages_hit {
            return Some(true);
        }
        let threads_hit = matches!(
            self.threads.dispatch(key),
            DispatchOutcome::Matched(ChatThreadsAction::OpenHelp)
        );
        self.threads.reset_pending();
        if threads_hit {
            return Some(true);
        }
        let drafts_hit = matches!(
            self.drafts.dispatch(key),
            DispatchOutcome::Matched(ChatDraftsAction::OpenHelp)
        );
        self.drafts.reset_pending();
        drafts_hit.then_some(true)
    }

    /// Clears any in-progress multi-key chord state across all chat and common keymaps.
    pub(crate) fn reset_pending(&mut self) {
        if self.pending_prefix().is_some() {
            self.common.reset_pending();
            self.global.reset_pending();
            self.sidebar.reset_pending();
            self.messages.reset_pending();
            self.threads.reset_pending();
            self.drafts.reset_pending();
            self.composer.reset_pending();
            self.modals.reset_pending();
        }
    }
}

fn load_section<A: Copy + Eq + Ord + std::hash::Hash + std::fmt::Debug>(
    mut map: Keymap<A>,
    file: &KeymapFile,
    section: &str,
    parse_name: impl Fn(&str) -> Option<A>,
) -> Keymap<A> {
    map.apply_overrides(&file.typed_section_overrides("chat", section, parse_name));
    map
}

fn load_inherited_section<S: Copy, A: Copy + Eq + Ord + std::hash::Hash + std::fmt::Debug>(
    mut map: Keymap<A>,
    (common_overrides, convert): (
        &std::collections::BTreeMap<S, Vec<String>>,
        impl Fn(S) -> Option<A>,
    ),
    file: &KeymapFile,
    (section, parse_name): (&str, impl Fn(&str) -> Option<A>),
) -> Keymap<A> {
    map.apply_overrides(&map_overrides(common_overrides, convert));
    load_section(map, file, section, parse_name)
}
