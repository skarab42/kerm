//! Meet-specific semantic keybinding actions, 3-layer preset/file resolution, and chord tracking.

mod actions;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use kerm_tui::{
    CommonComposerAction, CommonKeymap, CommonNavAction, Keymap, KeymapFile, KeymapPreset,
    define_scaffold_sections, keymap::common_nav_defaults,
};

pub(crate) use self::actions::{MeetControlsAction, MeetGlobalAction, MeetLobbyAction};

/// Resolved keybinding tables for `kerm-meet` across all 3 cascade layers:
/// 1. Built-in [`KeymapPreset`] (`default`, `vim`, `vscode`)
/// 2. Shared `[common.*]` overrides from a custom keymap file
/// 3. App-specific `[meet.*]` overrides from a custom keymap file
#[derive(Debug, Clone)]
pub(crate) struct MeetKeymap {
    pub(crate) preset: KeymapPreset,
    pub(crate) common: CommonKeymap,
    pub(crate) global: Keymap<MeetGlobalAction>,
    pub(crate) lobby: Keymap<MeetLobbyAction>,
    pub(crate) controls: Keymap<MeetControlsAction>,
    pub(crate) composer: Keymap<CommonComposerAction>,
}

impl Default for MeetKeymap {
    fn default() -> Self {
        Self::from_preset(KeymapPreset::default())
    }
}

impl MeetKeymap {
    /// Builds a [`MeetKeymap`] directly from `preset` with no user file overrides.
    #[must_use]
    pub(crate) fn from_preset(preset: KeymapPreset) -> Self {
        Self::load(preset, &KeymapFile::default())
    }

    /// Builds a [`MeetKeymap`] from `preset` layered with `[common.*]` and `[meet.*]` overrides.
    #[must_use]
    pub(crate) fn load(preset: KeymapPreset, file: &KeymapFile) -> Self {
        let common = CommonKeymap::load(preset, file);

        let mut global = Keymap::from_defaults(&[(MeetGlobalAction::OpenThemePicker, &["Ctrl+T"])]);
        global.apply_overrides(&file.typed_section_overrides(
            "meet",
            "global",
            MeetGlobalAction::parse_name,
        ));

        let mut lobby = Keymap::from_defaults(&[(MeetLobbyAction::RandomRoom, &["Ctrl+N"])]);
        lobby.apply_overrides(&file.typed_section_overrides(
            "meet",
            "lobby",
            MeetLobbyAction::parse_name,
        ));

        let mut controls = build_controls_defaults(preset);
        let nav_overrides: BTreeMap<MeetControlsAction, Vec<String>> = file
            .common_nav_overrides()
            .into_iter()
            .filter_map(|(action, specs)| Some((nav_to_controls(action)?, specs)))
            .collect();
        controls.apply_overrides(&nav_overrides);
        controls.apply_overrides(&file.typed_section_overrides(
            "meet",
            "controls",
            MeetControlsAction::parse_name,
        ));

        let mut composer = common.composer.clone();
        composer.apply_overrides(&file.typed_section_overrides(
            "meet",
            "composer",
            CommonComposerAction::parse_name,
        ));

        Self {
            preset,
            common,
            global,
            lobby,
            controls,
            composer,
        }
    }

    /// Returns the formatted pending chord prefix from any active keymap table, if any.
    #[must_use]
    pub(crate) fn pending_prefix(&self) -> Option<String> {
        self.controls
            .pending_prefix()
            .or_else(|| self.composer.pending_prefix())
            .or_else(|| self.lobby.pending_prefix())
            .or_else(|| self.global.pending_prefix())
            .or_else(|| self.common.nav.pending_prefix())
            .or_else(|| self.common.global.pending_prefix())
            .or_else(|| self.common.composer.pending_prefix())
            .or_else(|| self.common.modal.pending_prefix())
    }

    define_scaffold_sections!(
        pub(crate) fn scaffold_sections,
        "meet",
        Self::from_preset,
        [
            ("global", None, global),
            ("lobby", None, lobby),
            (
                "controls",
                Some("Inherits [common.nav] motions (excluding left/right/confirm/cancel)."),
                controls
            ),
            (
                "composer",
                Some("Inherits [common.composer]; overrides here apply only to room chat."),
                composer
            ),
        ]
    );

    /// Clears any in-progress multi-key chord state across all meet and common keymaps.
    pub(crate) fn reset_pending(&mut self) {
        if self.pending_prefix().is_none() {
            return;
        }
        self.controls.reset_pending();
        self.composer.reset_pending();
        self.lobby.reset_pending();
        self.global.reset_pending();
        self.common.reset_pending();
    }
}

const CONTROLS_SHARED: &[(MeetControlsAction, &[&str])] = &[
    (MeetControlsAction::ToggleMic, &["m"]),
    (MeetControlsAction::ToggleCamera, &["v"]),
    (MeetControlsAction::ToggleHand, &["h"]),
    (MeetControlsAction::ToggleVideoStage, &["w"]),
    (MeetControlsAction::NextSpeaker, &["n"]),
    (MeetControlsAction::PrevSpeaker, &["p"]),
    (MeetControlsAction::OpenAudioPicker, &["a"]),
    (MeetControlsAction::OpenCameraPicker, &["c"]),
    (MeetControlsAction::LeaveRoom, &["l"]),
];

fn build_controls_defaults(preset: KeymapPreset) -> Keymap<MeetControlsAction> {
    let mut entries: Vec<(MeetControlsAction, &[&str])> = common_nav_defaults(preset)
        .iter()
        .filter_map(|&(action, specs)| Some((nav_to_controls(action)?, specs)))
        .collect();
    entries.extend_from_slice(CONTROLS_SHARED);
    let help_keys: &[&str] = match preset {
        KeymapPreset::Default | KeymapPreset::Vim => &["?"],
        KeymapPreset::Vscode => &["F1", "?"],
    };
    entries.push((MeetControlsAction::OpenHelp, help_keys));
    Keymap::from_defaults(&entries)
}

const fn nav_to_controls(action: CommonNavAction) -> Option<MeetControlsAction> {
    match action {
        CommonNavAction::MoveUp => Some(MeetControlsAction::MoveUp),
        CommonNavAction::MoveDown => Some(MeetControlsAction::MoveDown),
        CommonNavAction::PageUp => Some(MeetControlsAction::PageUp),
        CommonNavAction::PageDown => Some(MeetControlsAction::PageDown),
        CommonNavAction::HalfPageUp => Some(MeetControlsAction::HalfPageUp),
        CommonNavAction::HalfPageDown => Some(MeetControlsAction::HalfPageDown),
        CommonNavAction::JumpTop => Some(MeetControlsAction::JumpTop),
        CommonNavAction::JumpBottom => Some(MeetControlsAction::JumpBottom),
        CommonNavAction::MoveLeft
        | CommonNavAction::MoveRight
        | CommonNavAction::Confirm
        | CommonNavAction::Cancel => None,
    }
}
