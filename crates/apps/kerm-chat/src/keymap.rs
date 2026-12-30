//! Chat-specific semantic keybinding actions, 3-layer preset/file resolution, and chord tracking.

mod actions;
mod presets;
#[cfg(test)]
mod tests;

use kerm_tui::{
    ChordEventExt, CommonKeymap, DispatchOutcome, Keymap, KeymapFile, KeymapPreset, LayerMatch,
    define_scaffold_sections, event::KeyEvent,
};

pub(crate) use self::actions::{
    ChatChannelInfoAction, ChatComposerAction, ChatDraftsAction, ChatEditHistoryAction,
    ChatGlobalAction, ChatMessagesAction, ChatModalAction, ChatPinnedAction, ChatRemindersAction,
    ChatSidebarAction, ChatThreadsAction,
};
use self::presets::{
    CHAT_CHANNEL_INFO_DEFAULTS, CHAT_EDIT_HISTORY_DEFAULTS, CHAT_MODALS_DEFAULTS,
    CHAT_REMINDERS_DEFAULTS, build_composer_defaults, build_drafts_defaults, build_global_defaults,
    build_messages_defaults, build_sidebar_defaults, build_threads_defaults, chat_pinned_defaults,
    common_to_chat_composer, map_overrides, nav_to_drafts, nav_to_messages, nav_to_sidebar,
    nav_to_threads,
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
    pub(crate) pinned: Keymap<ChatPinnedAction>,
    pub(crate) reminders: Keymap<ChatRemindersAction>,
    pub(crate) channel_info: Keymap<ChatChannelInfoAction>,
    pub(crate) edit_history: Keymap<ChatEditHistoryAction>,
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
            modals: load_defaults(CHAT_MODALS_DEFAULTS, file, "modals"),
            pinned: load_defaults(chat_pinned_defaults(preset), file, "pinned"),
            reminders: load_defaults(CHAT_REMINDERS_DEFAULTS, file, "reminders"),
            channel_info: load_defaults(CHAT_CHANNEL_INFO_DEFAULTS, file, "channel_info"),
            edit_history: load_defaults(CHAT_EDIT_HISTORY_DEFAULTS, file, "edit_history"),
        }
    }

    /// Returns the formatted pending chord prefix from the centralized [`kerm_tui::ChordState`].
    #[must_use]
    pub(crate) fn pending_prefix(&self) -> Option<String> {
        self.common.chord.pending_prefix()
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
            ("pinned", None, pinned),
            ("reminders", None, reminders),
            ("channel_info", None, channel_info),
            ("edit_history", None, edit_history),
        ]
    );

    /// Checks whether `key` toggles the `/help` modal closed via `ToggleHelp` or pane `OpenHelp`.
    ///
    /// Returns `Some(true)` to close the modal, `Some(false)` when a `ToggleHelp` chord is pending
    /// or aborted (swallowing the key), or `None` when `key` should fall through to standard modal
    /// handling.
    pub(crate) fn dispatch_help_toggle(&mut self, key: KeyEvent) -> Option<bool> {
        let global = &self.global;
        let sidebar = &self.sidebar;
        let messages = &self.messages;
        let threads = &self.threads;
        let drafts = &self.drafts;
        let outcome = self
            .common
            .chord
            .dispatch_key_layers_with(key, false, |seq| {
                global
                    .probe_filtered(seq, |a| matches!(a, ChatGlobalAction::ToggleHelp))
                    .map(|_| ())
                    .or_else(|| {
                        let hit = sidebar.find_exact_match(seq)
                            == Some(ChatSidebarAction::OpenHelp)
                            || messages.find_exact_match(seq) == Some(ChatMessagesAction::OpenHelp)
                            || threads.find_exact_match(seq) == Some(ChatThreadsAction::OpenHelp)
                            || drafts.find_exact_match(seq) == Some(ChatDraftsAction::OpenHelp);
                        if hit {
                            LayerMatch::Exact(())
                        } else {
                            LayerMatch::None
                        }
                    })
            });
        match outcome {
            DispatchOutcome::Matched(()) => Some(true),
            DispatchOutcome::Pending(_) | DispatchOutcome::Aborted => Some(false),
            DispatchOutcome::Unmatched => None,
        }
    }

    /// Clears any in-progress multi-key chord state.
    pub(crate) fn reset_pending(&mut self) {
        self.common.reset_pending();
    }
}

fn load_defaults<A: Copy + Eq + Ord + std::hash::Hash + std::fmt::Debug + std::str::FromStr>(
    defaults: &[(A, &[&str])],
    file: &KeymapFile,
    section: &str,
) -> Keymap<A> {
    load_section(Keymap::from_defaults(defaults), file, section, |raw| {
        raw.parse().ok()
    })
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
