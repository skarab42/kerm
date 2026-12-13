//! Configurable keybinding engine, built-in presets, and `keymap.toml` override loader.

pub mod file;
pub mod format;
pub mod preset;
pub mod table;

#[cfg(test)]
mod tests;

use std::str::FromStr;

pub use file::{KeySpec, KeymapFile, ensure_keymap_file, open_file_in_os, open_target_in_os};
pub use format::{format_key_input, format_key_inputs, format_key_seq};
pub use preset::{
    KeymapPreset, common_composer_defaults, common_global_defaults, common_modal_defaults,
    common_nav_defaults,
};
pub use table::{DispatchOutcome, Keymap, parse_key_seq};

macro_rules! impl_action_names {
    ($ty:ty, [$(($variant:ident, $name:literal)),+ $(,)?]) => {
        impl $ty {
            const NAMES: &[(Self, &str)] = &[$( (Self::$variant, $name) ),+];

            /// Returns the canonical `snake_case` TOML key name for this action.
            #[must_use]
            pub fn as_str(self) -> &'static str {
                lookup_action_name(Self::NAMES, self)
            }

            /// Parses a `snake_case` action name from `keymap.toml`.
            #[must_use]
            pub fn parse_name(raw: &str) -> Option<Self> {
                parse_action_name(Self::NAMES, raw)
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
        (Quit, "quit"),
        (FocusNext, "focus_next"),
        (FocusPrev, "focus_prev"),
        (Dismiss, "dismiss"),
        (Redraw, "redraw"),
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
        (Cancel, "cancel"),
    ]
);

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
        (Send, "send"),
        (Newline, "newline"),
        (ClearInput, "clear_input"),
        (HistoryPrev, "history_prev"),
        (HistoryNext, "history_next"),
    ]
);

/// Shared modal control actions (`[common.modal]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CommonModalAction {
    /// Toggle a checkbox, radio option, or boolean control.
    Toggle,
    /// Send a test notification from the `/notify` settings modal.
    TestNotification,
    /// Confirm a yes/no modal dialog.
    ConfirmYes,
    /// Decline or cancel a yes/no modal dialog.
    ConfirmNo,
}

impl_action_names!(
    CommonModalAction,
    [
        (Toggle, "toggle"),
        (TestNotification, "test_notification"),
        (ConfirmYes, "confirm_yes"),
        (ConfirmNo, "confirm_no"),
    ]
);

fn lookup_action_name<A: Copy + Eq>(table: &[(A, &'static str)], target: A) -> &'static str {
    table
        .iter()
        .find_map(|&(action, name)| (action == target).then_some(name))
        .unwrap_or("")
}

fn parse_action_name<A: Copy>(table: &[(A, &'static str)], raw: &str) -> Option<A> {
    let needle = raw.trim();
    table
        .iter()
        .find_map(|&(action, name)| (name == needle).then_some(action))
}

/// Resolved shared keymaps (`global`, `nav`, `composer`, `modal`) for a [`KeymapPreset`] + [`KeymapFile`].
#[derive(Debug, Clone)]
pub struct CommonKeymap {
    /// Active built-in keybinding preset.
    pub preset: KeymapPreset,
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
            global,
            nav,
            composer,
            modal,
        }
    }

    /// Clears any in-progress multi-key chord state across all common keymaps.
    pub fn reset_pending(&mut self) {
        self.global.reset_pending();
        self.nav.reset_pending();
        self.composer.reset_pending();
        self.modal.reset_pending();
    }
}
