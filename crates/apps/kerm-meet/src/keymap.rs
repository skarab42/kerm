//! Meet-specific semantic keybinding actions, 3-layer preset/file resolution, and chord tracking.

#[cfg(test)]
mod tests;

use std::{collections::BTreeMap, str::FromStr};

use kerm_tui::{
    CommonComposerAction, CommonKeymap, CommonNavAction, Keymap, KeymapFile, KeymapPreset,
    keymap::common_nav_defaults,
};

/// Global `kerm-meet` shortcuts (`[meet.global]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum MeetGlobalAction {
    /// Open the interactive live-preview theme picker modal.
    OpenThemePicker,
}

impl MeetGlobalAction {
    /// Parses a `snake_case` action name from `[meet.global]` in `keymap.toml`.
    #[must_use]
    pub(crate) fn parse_name(raw: &str) -> Option<Self> {
        (raw.trim() == "open_theme_picker").then_some(Self::OpenThemePicker)
    }
}

impl FromStr for MeetGlobalAction {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse_name(s).ok_or(())
    }
}

/// Lobby-specific actions (`[meet.lobby]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum MeetLobbyAction {
    /// Generate a random room name and focus the room input field.
    RandomRoom,
}

impl MeetLobbyAction {
    /// Parses a `snake_case` action name from `[meet.lobby]` in `keymap.toml`.
    #[must_use]
    pub(crate) fn parse_name(raw: &str) -> Option<Self> {
        (raw.trim() == "random_room").then_some(Self::RandomRoom)
    }
}

impl FromStr for MeetLobbyAction {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse_name(s).ok_or(())
    }
}

/// Room controls & participant-list actions (`[meet.controls]`, inheriting non-conflicting
/// `[common.nav]` motions without `move_left`/`move_right`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum MeetControlsAction {
    /// Scroll the participant list up by one row.
    MoveUp,
    /// Scroll the participant list down by one row.
    MoveDown,
    /// Scroll the room chat stream up by a page.
    PageUp,
    /// Scroll the room chat stream down by a page.
    PageDown,
    /// Scroll the room chat stream up by half a page.
    HalfPageUp,
    /// Scroll the room chat stream down by half a page.
    HalfPageDown,
    /// Jump to the oldest retained room chat message.
    JumpTop,
    /// Jump to the newest room chat message at the bottom.
    JumpBottom,
    /// Toggle local microphone mute.
    ToggleMic,
    /// Toggle local camera mute.
    ToggleCamera,
    /// Toggle local raised-hand state.
    ToggleHand,
    /// Toggle remote video stage rendering.
    ToggleVideoStage,
    /// Pin the next video speaker.
    NextSpeaker,
    /// Pin the previous video speaker.
    PrevSpeaker,
    /// Open the audio device picker modal.
    OpenAudioPicker,
    /// Open the webcam device picker modal.
    OpenCameraPicker,
    /// Leave the active room and return to the lobby.
    LeaveRoom,
    /// Open the scrollable `/help` modal.
    OpenHelp,
}

impl MeetControlsAction {
    /// Parses a `snake_case` action name from `[meet.controls]` in `keymap.toml`.
    #[must_use]
    pub(crate) fn parse_name(raw: &str) -> Option<Self> {
        match raw.trim() {
            "move_up" => Some(Self::MoveUp),
            "move_down" => Some(Self::MoveDown),
            "page_up" => Some(Self::PageUp),
            "page_down" => Some(Self::PageDown),
            "half_page_up" => Some(Self::HalfPageUp),
            "half_page_down" => Some(Self::HalfPageDown),
            "jump_top" => Some(Self::JumpTop),
            "jump_bottom" => Some(Self::JumpBottom),
            "toggle_mic" => Some(Self::ToggleMic),
            "toggle_camera" => Some(Self::ToggleCamera),
            "toggle_hand" => Some(Self::ToggleHand),
            "toggle_video_stage" => Some(Self::ToggleVideoStage),
            "next_speaker" => Some(Self::NextSpeaker),
            "prev_speaker" => Some(Self::PrevSpeaker),
            "open_audio_picker" => Some(Self::OpenAudioPicker),
            "open_camera_picker" => Some(Self::OpenCameraPicker),
            "leave_room" => Some(Self::LeaveRoom),
            "open_help" => Some(Self::OpenHelp),
            _ => None,
        }
    }
}

impl FromStr for MeetControlsAction {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse_name(s).ok_or(())
    }
}

/// Resolved keybinding tables for `kerm-meet` across all 3 cascade layers:
/// 1. Built-in [`KeymapPreset`] (`default`, `vim`, `vscode`)
/// 2. Shared `[common.*]` overrides from `keymap.toml`
/// 3. App-specific `[meet.*]` overrides from `keymap.toml`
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
