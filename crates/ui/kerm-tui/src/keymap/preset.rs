//! Built-in keybinding presets (`default`, `vim`) and shared common binding matrices.

use clap::ValueEnum;
use kerm_app::presets::{join_preset_names, parse_preset_name};
use serde::{Deserialize, Serialize};

use super::{CommonComposerAction, CommonGlobalAction, CommonModalAction, CommonNavAction};

/// Built-in keybinding presets selectable via `--keymap`, `/keymap`, or `config.toml`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeymapPreset {
    /// kChat-compatible & intuitive TUI defaults (arrow navigation, `Home`/`End`, `Esc`, `Ctrl+C` quit).
    #[default]
    Default,
    /// Vim-first bindings (`h`/`j`/`k`/`l`, `Ctrl+U`/`Ctrl+D`, `Ctrl+B`, `g g`/`{`, `G`/`}`, `q` cancel).
    Vim,
}

impl KeymapPreset {
    /// Canonical list of all built-in keymap presets.
    pub const ALL: &[Self] = &[Self::Default, Self::Vim];

    /// Parses a preset name case-insensitively (`default`, `vim`).
    #[must_use]
    pub fn parse_name(raw: &str) -> Option<Self> {
        parse_preset_name(Self::ALL, Self::as_str, raw)
    }

    /// Returns a comma-separated list of all built-in preset names.
    #[must_use]
    pub fn available_names() -> String {
        join_preset_names(Self::ALL, Self::as_str)
    }

    const fn meta(self) -> (&'static str, &'static str) {
        match self {
            Self::Default => ("default", "Default"),
            Self::Vim => ("vim", "Vim"),
        }
    }

    /// Returns the canonical lowercase identifier for this preset.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.meta().0
    }

    /// Returns a human-friendly display label for this preset.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        self.meta().1
    }
}

const COMMON_GLOBAL_DEFAULTS: &[(CommonGlobalAction, &[&str])] = &[
    (CommonGlobalAction::Quit, &["Ctrl+C"]),
    (CommonGlobalAction::FocusNext, &["Tab"]),
    (CommonGlobalAction::FocusPrev, &["Shift+Tab"]),
    (CommonGlobalAction::Dismiss, &["Esc"]),
    (CommonGlobalAction::Redraw, &["F5", "Ctrl+L"]),
];

/// Returns the default `[common.global]` bindings for `preset`.
#[must_use]
pub const fn common_global_defaults(
    _preset: KeymapPreset,
) -> &'static [(CommonGlobalAction, &'static [&'static str])] {
    COMMON_GLOBAL_DEFAULTS
}

/// Returns the default `[common.nav]` bindings for `preset`.
#[must_use]
pub const fn common_nav_defaults(
    preset: KeymapPreset,
) -> &'static [(CommonNavAction, &'static [&'static str])] {
    match preset {
        KeymapPreset::Default => &[
            (CommonNavAction::MoveUp, &["Up"]),
            (CommonNavAction::MoveDown, &["Down"]),
            (CommonNavAction::MoveLeft, &["Left"]),
            (CommonNavAction::MoveRight, &["Right"]),
            (CommonNavAction::PageUp, &["PageUp"]),
            (CommonNavAction::PageDown, &["PageDown"]),
            (CommonNavAction::HalfPageUp, &[]),
            (CommonNavAction::HalfPageDown, &[]),
            (CommonNavAction::JumpTop, &["Home"]),
            (CommonNavAction::JumpBottom, &["End"]),
            (CommonNavAction::Confirm, &["Enter"]),
            (CommonNavAction::Cancel, &["Esc"]),
        ],
        KeymapPreset::Vim => &[
            (CommonNavAction::MoveUp, &["k", "Up", "Ctrl+P"]),
            (CommonNavAction::MoveDown, &["j", "Down", "Ctrl+N"]),
            (CommonNavAction::MoveLeft, &["h", "Left"]),
            (CommonNavAction::MoveRight, &["l", "Right"]),
            (CommonNavAction::PageUp, &["PageUp", "Ctrl+B"]),
            (CommonNavAction::PageDown, &["PageDown"]),
            (CommonNavAction::HalfPageUp, &["Ctrl+U"]),
            (CommonNavAction::HalfPageDown, &["Ctrl+D"]),
            (CommonNavAction::JumpTop, &["g g", "{", "Home"]),
            (CommonNavAction::JumpBottom, &["G", "}", "End"]),
            (CommonNavAction::Confirm, &["Enter"]),
            (CommonNavAction::Cancel, &["Esc", "q"]),
        ],
    }
}

/// Returns the default `[common.composer]` bindings for `preset`.
#[must_use]
pub const fn common_composer_defaults(
    _preset: KeymapPreset,
) -> &'static [(CommonComposerAction, &'static [&'static str])] {
    &[
        (CommonComposerAction::Send, &["Enter"]),
        (
            CommonComposerAction::Newline,
            &["Shift+Enter", "Alt+Enter", "Ctrl+J"],
        ),
        (CommonComposerAction::ClearInput, &["Ctrl+U"]),
        (CommonComposerAction::HistoryPrev, &["Up"]),
        (CommonComposerAction::HistoryNext, &["Down"]),
    ]
}

const COMMON_MODAL_DEFAULTS: &[(CommonModalAction, &[&str])] = &[
    (CommonModalAction::Toggle, &["Space"]),
    (CommonModalAction::ToggleAutoTheme, &["a", "A"]),
    (CommonModalAction::TestNotification, &["t", "T"]),
    (CommonModalAction::ConfirmYes, &["y", "Y"]),
    (CommonModalAction::ConfirmNo, &["n", "N"]),
    (CommonModalAction::FilterPrev, &["Alt+Left"]),
    (CommonModalAction::FilterNext, &["Alt+Right"]),
    (CommonModalAction::Tab1, &["Alt+1"]),
    (CommonModalAction::Tab2, &["Alt+2"]),
    (CommonModalAction::Tab3, &["Alt+3"]),
    (CommonModalAction::Tab4, &["Alt+4"]),
];

/// Returns the default `[common.modal]` bindings for `preset`.
#[must_use]
pub const fn common_modal_defaults(
    _preset: KeymapPreset,
) -> &'static [(CommonModalAction, &'static [&'static str])] {
    COMMON_MODAL_DEFAULTS
}
