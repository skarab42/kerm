//! Semantic action enums and `snake_case` TOML name mappings for `kerm-meet`.

use std::str::FromStr;

/// Global `kerm-meet` shortcuts (`[meet.global]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum MeetGlobalAction {
    /// Open the interactive live-preview theme picker modal.
    OpenThemePicker,
}

impl MeetGlobalAction {
    /// All variants of this action enum in canonical scaffold order.
    pub(crate) const ALL: &[Self] = &[Self::OpenThemePicker];

    /// Returns the canonical `snake_case` TOML key name for this action.
    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::OpenThemePicker => "open_theme_picker",
        }
    }

    /// Returns a concise English description for custom keymap scaffold comments.
    #[must_use]
    pub(crate) const fn description(self) -> &'static str {
        match self {
            Self::OpenThemePicker => "Open theme picker modal",
        }
    }

    /// Parses a `snake_case` action name from `[meet.global]` in a custom keymap `.toml` file.
    #[must_use]
    pub(crate) fn parse_name(raw: &str) -> Option<Self> {
        (raw.trim() == "open_theme_picker").then_some(Self::OpenThemePicker)
    }
}

impl kerm_tui::ScaffoldAction for MeetGlobalAction {
    const ALL: &'static [Self] = Self::ALL;

    fn as_str(self) -> &'static str {
        Self::as_str(self)
    }

    fn description(self) -> &'static str {
        Self::description(self)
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
    /// All variants of this action enum in canonical scaffold order.
    pub(crate) const ALL: &[Self] = &[Self::RandomRoom];

    /// Returns the canonical `snake_case` TOML key name for this action.
    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::RandomRoom => "random_room",
        }
    }

    /// Returns a concise English description for custom keymap scaffold comments.
    #[must_use]
    pub(crate) const fn description(self) -> &'static str {
        match self {
            Self::RandomRoom => "Generate random room name",
        }
    }

    /// Parses a `snake_case` action name from `[meet.lobby]` in a custom keymap `.toml` file.
    #[must_use]
    pub(crate) fn parse_name(raw: &str) -> Option<Self> {
        (raw.trim() == "random_room").then_some(Self::RandomRoom)
    }
}

impl kerm_tui::ScaffoldAction for MeetLobbyAction {
    const ALL: &'static [Self] = Self::ALL;

    fn as_str(self) -> &'static str {
        Self::as_str(self)
    }

    fn description(self) -> &'static str {
        Self::description(self)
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
    /// All variants of this action enum in canonical scaffold order.
    pub(crate) const ALL: &[Self] = &[
        Self::MoveUp,
        Self::MoveDown,
        Self::PageUp,
        Self::PageDown,
        Self::HalfPageUp,
        Self::HalfPageDown,
        Self::JumpTop,
        Self::JumpBottom,
        Self::ToggleMic,
        Self::ToggleCamera,
        Self::ToggleHand,
        Self::ToggleVideoStage,
        Self::NextSpeaker,
        Self::PrevSpeaker,
        Self::OpenAudioPicker,
        Self::OpenCameraPicker,
        Self::LeaveRoom,
        Self::OpenHelp,
    ];

    const META: &[(Self, &str, &str)] = &[
        (Self::MoveUp, "move_up", "Scroll participant list up"),
        (Self::MoveDown, "move_down", "Scroll participant list down"),
        (Self::PageUp, "page_up", "Scroll room chat up one page"),
        (
            Self::PageDown,
            "page_down",
            "Scroll room chat down one page",
        ),
        (
            Self::HalfPageUp,
            "half_page_up",
            "Scroll room chat up half a page",
        ),
        (
            Self::HalfPageDown,
            "half_page_down",
            "Scroll room chat down half a page",
        ),
        (
            Self::JumpTop,
            "jump_top",
            "Jump to oldest room chat message",
        ),
        (
            Self::JumpBottom,
            "jump_bottom",
            "Jump to newest room chat message",
        ),
        (
            Self::ToggleMic,
            "toggle_mic",
            "Toggle local microphone mute",
        ),
        (
            Self::ToggleCamera,
            "toggle_camera",
            "Toggle local camera mute",
        ),
        (Self::ToggleHand, "toggle_hand", "Toggle raised hand"),
        (
            Self::ToggleVideoStage,
            "toggle_video_stage",
            "Toggle remote video stage",
        ),
        (Self::NextSpeaker, "next_speaker", "Pin next video speaker"),
        (
            Self::PrevSpeaker,
            "prev_speaker",
            "Pin previous video speaker",
        ),
        (
            Self::OpenAudioPicker,
            "open_audio_picker",
            "Open audio device picker",
        ),
        (
            Self::OpenCameraPicker,
            "open_camera_picker",
            "Open camera device picker",
        ),
        (
            Self::LeaveRoom,
            "leave_room",
            "Leave room and return to lobby",
        ),
        (Self::OpenHelp, "open_help", "Open help modal"),
    ];

    fn meta(self) -> (&'static str, &'static str) {
        Self::META
            .iter()
            .find_map(|&(action, name, desc)| (action == self).then_some((name, desc)))
            .unwrap_or(("", ""))
    }

    /// Returns the canonical `snake_case` TOML key name for this action.
    #[must_use]
    pub(crate) fn as_str(self) -> &'static str {
        self.meta().0
    }

    /// Returns a concise English description for custom keymap scaffold comments.
    #[must_use]
    pub(crate) fn description(self) -> &'static str {
        self.meta().1
    }

    /// Parses a `snake_case` action name from `[meet.controls]` in a custom keymap `.toml` file.
    #[must_use]
    pub(crate) fn parse_name(raw: &str) -> Option<Self> {
        let needle = raw.trim();
        Self::META
            .iter()
            .find_map(|&(action, name, _)| (name == needle).then_some(action))
    }
}

impl kerm_tui::ScaffoldAction for MeetControlsAction {
    const ALL: &'static [Self] = Self::ALL;

    fn as_str(self) -> &'static str {
        Self::as_str(self)
    }

    fn description(self) -> &'static str {
        Self::description(self)
    }
}

impl FromStr for MeetControlsAction {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse_name(s).ok_or(())
    }
}
