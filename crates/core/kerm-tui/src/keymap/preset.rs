//! Built-in keybinding presets (`default`, `vim`, `vscode`) and shared common binding matrices.

use clap::ValueEnum;
use serde::{Deserialize, Serialize};

use super::{CommonComposerAction, CommonGlobalAction, CommonModalAction, CommonNavAction};

/// Built-in keybinding presets selectable via `--keymap`, `/keymap`, or `config.toml`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeymapPreset {
    /// Balanced default bindings (arrows + Vim `j`/`k`/`h`/`l` navigation, `Ctrl+C` quit).
    #[default]
    Default,
    /// Vim-first bindings (`k`/`j`/`h`/`l`, `Ctrl+U`/`Ctrl+D`, `g g`/`{`, `G`/`}`).
    Vim,
    /// VS Code / IDE-style bindings (arrow navigation, `Ctrl+C`/`Ctrl+Q` quit, no single-letter nav).
    Vscode,
}

impl KeymapPreset {
    /// Canonical list of all built-in keymap presets.
    pub const ALL: &[Self] = &[Self::Default, Self::Vim, Self::Vscode];

    /// Parses a preset name case-insensitively (`default`, `vim`, `vscode`).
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
            Self::Vscode => ("vscode", "VS Code"),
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

pub(crate) fn parse_preset_name<T: Copy>(
    all: &[T],
    name_of: fn(T) -> &'static str,
    raw: &str,
) -> Option<T> {
    let needle = raw.trim();
    all.iter()
        .copied()
        .find(|&preset| name_of(preset).eq_ignore_ascii_case(needle))
}

pub(crate) fn join_preset_names<T: Copy>(all: &[T], name_of: fn(T) -> &'static str) -> String {
    all.iter()
        .copied()
        .map(name_of)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Returns the default `[common.global]` bindings for `preset`.
#[must_use]
pub const fn common_global_defaults(
    preset: KeymapPreset,
) -> &'static [(CommonGlobalAction, &'static [&'static str])] {
    match preset {
        KeymapPreset::Default | KeymapPreset::Vim => &[
            (CommonGlobalAction::Quit, &["Ctrl+C"]),
            (CommonGlobalAction::FocusNext, &["Tab"]),
            (CommonGlobalAction::FocusPrev, &["Shift+Tab"]),
            (CommonGlobalAction::Dismiss, &["Esc"]),
            (CommonGlobalAction::Redraw, &["F5", "Ctrl+L"]),
        ],
        KeymapPreset::Vscode => &[
            (CommonGlobalAction::Quit, &["Ctrl+C", "Ctrl+Q"]),
            (CommonGlobalAction::FocusNext, &["Tab"]),
            (CommonGlobalAction::FocusPrev, &["Shift+Tab"]),
            (CommonGlobalAction::Dismiss, &["Esc"]),
            (CommonGlobalAction::Redraw, &["F5", "Ctrl+L"]),
        ],
    }
}

/// Returns the default `[common.nav]` bindings for `preset`.
#[must_use]
pub const fn common_nav_defaults(
    preset: KeymapPreset,
) -> &'static [(CommonNavAction, &'static [&'static str])] {
    match preset {
        KeymapPreset::Default => &[
            (CommonNavAction::MoveUp, &["Up", "k", "Ctrl+P"]),
            (CommonNavAction::MoveDown, &["Down", "j", "Ctrl+N"]),
            (CommonNavAction::MoveLeft, &["Left", "h"]),
            (CommonNavAction::MoveRight, &["Right", "l"]),
            (CommonNavAction::PageUp, &["PageUp"]),
            (CommonNavAction::PageDown, &["PageDown"]),
            (CommonNavAction::HalfPageUp, &[]),
            (CommonNavAction::HalfPageDown, &[]),
            (CommonNavAction::JumpTop, &["Home"]),
            (CommonNavAction::JumpBottom, &["End", "G"]),
            (CommonNavAction::Confirm, &["Enter"]),
            (CommonNavAction::Cancel, &["Esc", "q"]),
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
        KeymapPreset::Vscode => &[
            (CommonNavAction::MoveUp, &["Up", "Ctrl+P"]),
            (CommonNavAction::MoveDown, &["Down", "Ctrl+N"]),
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
    (CommonModalAction::TestNotification, &["t", "T"]),
    (CommonModalAction::ConfirmYes, &["y", "Y"]),
    (CommonModalAction::ConfirmNo, &["n", "N"]),
];

/// Returns the default `[common.modal]` bindings for `preset`.
#[must_use]
pub const fn common_modal_defaults(
    _preset: KeymapPreset,
) -> &'static [(CommonModalAction, &'static [&'static str])] {
    COMMON_MODAL_DEFAULTS
}
