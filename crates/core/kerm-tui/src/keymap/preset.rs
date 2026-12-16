//! Built-in keybinding presets (`default`, `vim`, `vscode`) and shared common binding matrices.

pub use kerm_app::presets::KeymapPreset;

use super::{CommonComposerAction, CommonGlobalAction, CommonModalAction, CommonNavAction};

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
