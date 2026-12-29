//! Configurable keybinding engine, built-in presets, custom keymap registry, and `.toml` scaffolds.

pub mod chord;
pub mod file;
pub mod format;
mod input;
pub mod keys;
pub mod lifecycle;
mod parse;
pub mod preset;
pub mod registry;
pub mod scaffold;
pub mod table;
pub mod update;

#[cfg(test)]
mod tests;

use std::str::FromStr;

pub use chord::{ChordState, DispatchOutcome, LayerMatch, TwoLayerAction};
pub use file::{
    KeySpec, KeymapCommandArg, KeymapFile, KeymapTargetError, normalize_custom_keymap_name,
    parse_keymap_command_arg, resolve_keymap_custom_target,
};
pub use format::{
    format_key_input, format_key_input_toml, format_key_inputs, format_key_seq, format_key_seq_toml,
};
pub use keys::{Key, KeyInput, KeyMods, KeySeq, ParseKeyError, parse_key_seq};
pub use lifecycle::{
    KeymapBanner, KeymapFileOutcome, apply_keymap_file_outcome, create_and_open_keymap_file,
    create_keymap_file, open_existing_keymap_file,
};
pub use preset::{
    KeymapPreset, common_composer_defaults, common_global_defaults, common_modal_defaults,
    common_nav_defaults,
};
pub use registry::{KeymapEntry, KeymapRegistry};
pub use scaffold::{
    KeymapScaffoldEntry, KeymapScaffoldSection, ScaffoldAction, build_scaffold_section,
    common_scaffold_sections, render_keymap_scaffold,
};
pub use table::Keymap;
pub use update::update_keymap_file;

macro_rules! impl_action_names {
    ($ty:ty, [$(($variant:ident, $name:literal, $desc:literal)),+ $(,)?]) => {
        impl $ty {
            /// All variants of this action enum in canonical scaffold order.
            pub const ALL: &[Self] = &[$( Self::$variant ),+];

            const NAMES: &[(Self, &str)] = &[$( (Self::$variant, $name) ),+];

            const DESCRIPTIONS: &[(Self, &str)] = &[$( (Self::$variant, $desc) ),+];

            /// Returns the canonical `snake_case` TOML key name for this action.
            #[must_use]
            pub fn as_str(self) -> &'static str {
                lookup_action_str(Self::NAMES, self)
            }

            /// Returns a concise English description for custom keymap scaffold comments.
            #[must_use]
            pub fn description(self) -> &'static str {
                lookup_action_str(Self::DESCRIPTIONS, self)
            }

            /// Parses a `snake_case` action name from a custom keymap `.toml` file.
            #[must_use]
            pub fn parse_name(raw: &str) -> Option<Self> {
                parse_action_name(Self::NAMES, raw)
            }
        }

        impl ScaffoldAction for $ty {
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

/// Global semantic actions shared across all `kerm` TUI applications (`[common.global]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CommonGlobalAction {
    /// Exit the application immediately.
    Quit,
    /// Cycle keyboard focus to the next pane or control.
    FocusNext,
    /// Cycle keyboard focus to the previous pane or control.
    FocusPrev,
    /// Dismiss the active modal, overlay, or transient UI state.
    Dismiss,
    /// Clear and fully repaint the terminal screen.
    Redraw,
}

impl_action_names!(
    CommonGlobalAction,
    [
        (Quit, "quit", "Quit application"),
        (FocusNext, "focus_next", "Focus next pane"),
        (FocusPrev, "focus_prev", "Focus previous pane"),
        (Dismiss, "dismiss", "Dismiss modal or overlay"),
        (Redraw, "redraw", "Force terminal redraw"),
    ]
);

/// Shared list, modal, and viewport navigation actions (`[common.nav]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CommonNavAction {
    /// Move selection or scroll up by one item/line.
    MoveUp,
    /// Move selection or scroll down by one item/line.
    MoveDown,
    /// Move selection or focus left.
    MoveLeft,
    /// Move selection or focus right.
    MoveRight,
    /// Scroll up by a full page.
    PageUp,
    /// Scroll down by a full page.
    PageDown,
    /// Scroll up by half a page.
    HalfPageUp,
    /// Scroll down by half a page.
    HalfPageDown,
    /// Jump to the first item or top of the viewport.
    JumpTop,
    /// Jump to the last item or bottom of the viewport.
    JumpBottom,
    /// Confirm the highlighted selection.
    Confirm,
    /// Cancel or close the current picker/modal.
    Cancel,
}

impl_action_names!(
    CommonNavAction,
    [
        (MoveUp, "move_up", "Move selection or scroll up"),
        (MoveDown, "move_down", "Move selection or scroll down"),
        (MoveLeft, "move_left", "Move selection or focus left"),
        (MoveRight, "move_right", "Move selection or focus right"),
        (PageUp, "page_up", "Scroll up one page"),
        (PageDown, "page_down", "Scroll down one page"),
        (HalfPageUp, "half_page_up", "Scroll up half a page"),
        (HalfPageDown, "half_page_down", "Scroll down half a page"),
        (JumpTop, "jump_top", "Jump to top"),
        (JumpBottom, "jump_bottom", "Jump to bottom"),
        (Confirm, "confirm", "Confirm highlighted selection"),
        (Cancel, "cancel", "Cancel or close picker"),
    ]
);

impl CommonNavAction {
    /// Returns `true` for the four basic list-picker actions (`Cancel`, `Confirm`, `MoveUp`,
    /// `MoveDown`), useful with [`LayerMatch::filter_exact`] so unhandled viewport motions do not
    /// shadow secondary modal or composer layers.
    #[must_use]
    pub const fn is_basic_picker_nav(&self) -> bool {
        matches!(
            self,
            Self::Cancel | Self::Confirm | Self::MoveUp | Self::MoveDown
        )
    }
}

/// Shared text-composer actions (`[common.composer]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CommonComposerAction {
    /// Submit the composer buffer.
    Send,
    /// Insert a literal newline without submitting.
    Newline,
    /// Clear the current composer buffer.
    ClearInput,
    /// Recall the previous input-history entry.
    HistoryPrev,
    /// Recall the next input-history entry.
    HistoryNext,
}

impl_action_names!(
    CommonComposerAction,
    [
        (Send, "send", "Submit composer input"),
        (Newline, "newline", "Insert literal newline"),
        (ClearInput, "clear_input", "Clear composer input"),
        (HistoryPrev, "history_prev", "Previous input history entry"),
        (HistoryNext, "history_next", "Next input history entry"),
    ]
);

/// Shared modal control actions (`[common.modal]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CommonModalAction {
    /// Toggle a checkbox, radio option, or boolean control.
    Toggle,
    /// Toggle automatic light/dark theme switching in `/theme`.
    ToggleAutoTheme,
    /// Send a test notification from the `/notify` settings modal.
    TestNotification,
    /// Confirm a yes/no modal dialog.
    ConfirmYes,
    /// Decline or cancel a yes/no modal dialog.
    ConfirmNo,
    /// Cycle to the previous filter option in a modal.
    FilterPrev,
    /// Cycle to the next filter option in a modal.
    FilterNext,
    /// Switch to modal tab 1.
    Tab1,
    /// Switch to modal tab 2.
    Tab2,
    /// Switch to modal tab 3.
    Tab3,
    /// Switch to modal tab 4.
    Tab4,
}

impl_action_names!(
    CommonModalAction,
    [
        (Toggle, "toggle", "Toggle checkbox or radio option"),
        (
            ToggleAutoTheme,
            "toggle_auto_theme",
            "Toggle automatic light/dark theme"
        ),
        (
            TestNotification,
            "test_notification",
            "Send test notification"
        ),
        (ConfirmYes, "confirm_yes", "Confirm yes/no dialog"),
        (ConfirmNo, "confirm_no", "Decline yes/no dialog"),
        (FilterPrev, "filter_prev", "Previous filter option"),
        (FilterNext, "filter_next", "Next filter option"),
        (Tab1, "tab_1", "Switch to modal tab 1"),
        (Tab2, "tab_2", "Switch to modal tab 2"),
        (Tab3, "tab_3", "Switch to modal tab 3"),
        (Tab4, "tab_4", "Switch to modal tab 4"),
    ]
);

fn lookup_action_str<A: Copy + Eq>(table: &[(A, &'static str)], target: A) -> &'static str {
    table
        .iter()
        .find_map(|&(action, value)| (action == target).then_some(value))
        .unwrap_or("")
}

fn parse_action_name<A: Copy>(table: &[(A, &'static str)], raw: &str) -> Option<A> {
    let needle = raw.trim();
    table
        .iter()
        .find_map(|&(action, name)| (name == needle).then_some(action))
}

/// Resolved shared keymaps (`global`, `nav`, `composer`, `modal`) and centralized [`ChordState`]
/// for a [`KeymapPreset`] + [`KeymapFile`].
#[derive(Debug, Clone)]
pub struct CommonKeymap {
    /// Active built-in keybinding preset.
    pub preset: KeymapPreset,
    /// Single centralized multi-key chord state shared across all active keymap tables.
    pub chord: ChordState,
    /// Resolved `[common.global]` bindings.
    pub global: Keymap<CommonGlobalAction>,
    /// Resolved `[common.nav]` bindings.
    pub nav: Keymap<CommonNavAction>,
    /// Resolved `[common.composer]` bindings.
    pub composer: Keymap<CommonComposerAction>,
    /// Resolved `[common.modal]` bindings.
    pub modal: Keymap<CommonModalAction>,
}

impl Default for CommonKeymap {
    fn default() -> Self {
        Self::from_preset(KeymapPreset::default())
    }
}

impl CommonKeymap {
    /// Builds a [`CommonKeymap`] directly from `preset` with no user file overrides.
    #[must_use]
    pub fn from_preset(preset: KeymapPreset) -> Self {
        Self::load(preset, &KeymapFile::default())
    }

    /// Builds a [`CommonKeymap`] from `preset` layered with overrides from `file`.
    #[must_use]
    pub fn load(preset: KeymapPreset, file: &KeymapFile) -> Self {
        let mut global = Keymap::from_defaults(common_global_defaults(preset));
        global.apply_overrides(&file.common_global_overrides());

        let mut nav = Keymap::from_defaults(common_nav_defaults(preset));
        nav.apply_overrides(&file.common_nav_overrides());

        let mut composer = Keymap::from_defaults(common_composer_defaults(preset));
        composer.apply_overrides(&file.common_composer_overrides());

        let mut modal = Keymap::from_defaults(common_modal_defaults(preset));
        modal.apply_overrides(&file.common_modal_overrides());

        Self {
            preset,
            chord: ChordState::default(),
            global,
            nav,
            composer,
            modal,
        }
    }

    /// Clears any in-progress multi-key chord state.
    pub fn reset_pending(&mut self) {
        self.chord.reset();
    }

    /// Dispatches `key` across `[common.modal]` (`Toggle`) then `[common.nav]` in a single pass.
    pub fn dispatch_modal_nav(
        &mut self,
        key: termina::event::KeyEvent,
    ) -> DispatchOutcome<TwoLayerAction<CommonModalAction, CommonNavAction>> {
        self.chord
            .dispatch_pair_probe(&self.modal, &self.nav, key, |m, seq| {
                m.probe_filtered(seq, |a| matches!(a, CommonModalAction::Toggle))
            })
    }
}
