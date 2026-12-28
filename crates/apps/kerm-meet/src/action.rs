//! Pure TEA reducer mapping keyboard, mouse, paste, and signaling [`Action`]s into [`Effect`]s.

mod composer;
mod events;
mod input;
mod lobby;
mod mouse;
mod notify;
#[cfg(test)]
mod notify_tests;
mod overlays;
#[cfg(test)]
mod tests;
mod theme_keymap;
mod update;
#[cfg(test)]
mod update_tests;
mod video;

use kerm_core::{ReleaseInfo, UpdateCheckFrequency, UpdateEvent};
use kerm_meet_media::{
    AudioDevices, CameraDeviceInfo, VoiceCommand, VoiceEvent, VoiceSessionConfig,
};
use kerm_meet_rt::{DisplayName, MeetCommand, MeetEvent, RoomName};
use kerm_tui::{
    ColorScheme, CompletionVisibility, KeymapFile, KeymapPreset, ThemeFileOutcome, ThemePalette,
    event::{KeyEvent, MouseEvent},
};

pub(crate) use self::notify::sync_window_title;
use crate::{
    config::MeetNotificationConfig,
    state::{AppState, Overlay, RoomFocus, Screen},
};

/// Inbound TEA action processed synchronously by [`reduce`].
#[derive(Debug)]
pub(crate) enum Action {
    /// Keyboard event.
    Key(KeyEvent),
    /// Mouse click or scroll event.
    Mouse(MouseEvent),
    /// Bracketed paste text.
    Paste(String),
    /// Terminal window focus changed (`FocusGained` = `true`, `FocusLost` = `false`).
    FocusChanged(bool),
    /// Terminal reported a light or dark color-scheme preference (DEC Mode 2031).
    ColorSchemeChanged(ColorScheme),
    /// Periodic tick while connecting.
    Tick,
    /// Generation-fenced signaling event emitted by `kerm-meet-rt`.
    Meet { generation: u64, event: MeetEvent },
    /// Generation-fenced voice event emitted by `kerm-meet-media`.
    Voice { generation: u64, event: VoiceEvent },
    /// Generation-fenced local audio devices ready to display in `/audio` modal.
    AudioDevicesLoaded {
        generation: u64,
        devices: AudioDevices,
    },
    /// Generation-fenced local webcam devices ready to display in `/camera` modal.
    CameraDevicesLoaded {
        generation: u64,
        devices: Vec<CameraDeviceInfo>,
    },
    /// Programmatic auto-join requested via CLI positional room argument.
    JoinRequested(String),
    /// Generation-fenced result of resolving a 10-digit meeting code.
    MeetingCodeResolved {
        generation: u64,
        result: Result<RoomName, String>,
    },
    /// Optional Infomaniak `/2/profile` display name loaded asynchronously on lobby startup.
    ProfileNickLoaded(DisplayName),
    /// Reloaded custom `.toml` keymaps registry from disk.
    KeymapsReloaded(kerm_tui::KeymapRegistry),
    /// Result of creating, opening, or updating a custom keymap `.toml` file.
    KeymapFileResult(kerm_tui::KeymapFileOutcome),
    /// Reloaded custom `.toml` themes registry from disk.
    ThemesReloaded(kerm_tui::ThemeRegistry),
    /// Result of creating or opening a custom theme `.toml` in the OS default editor.
    ThemeFileResult(ThemeFileOutcome),
    /// Async update check or install lifecycle event.
    Update(UpdateEvent),
}

/// Declarative side effects executed by `runtime.rs` outside the pure reducer.
#[derive(Debug, PartialEq)]
pub(crate) enum Effect {
    /// Start a new XMPP/MUC/Jingle session tagged with `generation`.
    Connect {
        generation: u64,
        room: RoomName,
        nick: DisplayName,
    },
    /// Resolve a 10-digit kMeet conference code asynchronously.
    ResolveMeetingCode { generation: u64, digits: String },
    /// Discard any unconsumed one-shot initial JWT after a failed initial join.
    ClearPendingJwt,
    /// Send a command to the active signaling session.
    SendMeetCommand(MeetCommand),
    /// Disconnect and abort any active signaling and voice sessions.
    DisconnectSession,
    /// Start a live `WebRTC` voice session tagged with `generation`.
    StartVoice {
        generation: u64,
        config: Box<VoiceSessionConfig>,
    },
    /// Send a command to the active voice engine.
    SendVoiceCommand(VoiceCommand),
    /// Stop the active voice engine cleanly.
    StopVoice,
    /// Enumerate local audio devices off the UI thread and open `/audio`.
    LoadAudioDevices { generation: u64 },
    /// Enumerate local webcam devices off the UI thread and open `/camera`.
    LoadCameraDevices { generation: u64 },
    /// Persist a successfully joined room and display name to `config.toml`.
    RecordRecentRoom { room: String, nick: String },
    /// Persist preferred audio input/output device names to `config.toml`.
    SaveAudioDevices {
        input: Option<String>,
        output: Option<String>,
    },
    /// Persist preferred local webcam device name to `config.toml`.
    SaveCameraDevice(Option<String>),
    /// Persist a newly chosen theme name and automatic switching flag to shared `config.toml`.
    SaveTheme { name: String, auto: bool },
    /// Persist only `[ui] theme_auto` to shared `config.toml` (e.g. toggling inside `/theme`).
    SaveThemeAuto(bool),
    /// Create a brand-new `<themes_dir>/<name>.toml` file cloned from `source` and open it in the OS editor.
    CreateTheme { name: String, source: ThemePalette },
    /// Open an existing `<themes_dir>/<name>.toml` file in the OS editor.
    EditTheme { name: String },
    /// Reload custom `.toml` themes from `<themes_dir>`.
    ReloadThemes,
    /// Persist a newly chosen keymap name to shared `config.toml`.
    SaveKeymap(String),
    /// Create a brand-new `<keymaps_dir>/<name>.toml` file and open it in the OS editor.
    CreateKeymap {
        name: String,
        base: KeymapPreset,
        source_overrides: Option<KeymapFile>,
    },
    /// Open an existing `<keymaps_dir>/<name>.toml` file in the OS editor.
    EditKeymap { name: String },
    /// Non-destructively append missing sections/actions to `<keymaps_dir>/<name>.toml`.
    UpdateKeymap { name: String },
    /// Reload custom `.toml` keymaps from `<keymaps_dir>`.
    ReloadKeymaps,
    /// Persist `[meet.notifications]` settings to `config.toml`.
    SaveNotifications(MeetNotificationConfig),
    /// Persist `[ui] update_check` frequency to shared `config.toml`.
    SaveUpdateCheck(UpdateCheckFrequency),
    /// Run an explicit `GitHub` Releases check for `/update`.
    CheckForUpdate,
    /// Download, stage changelog, and install `ReleaseInfo` in place.
    InstallUpdate(Box<ReleaseInfo>),
    /// Emit a desktop/terminal notification and/or terminal bell.
    Notify {
        title: String,
        body: String,
        desktop: bool,
        bell: bool,
    },
    /// Update the terminal window/tab title (`OSC 0`); empty string resets it.
    SetWindowTitle(String),
    /// Clear and force a full terminal repaint on the next frame.
    Redraw,
}

/// Pure TEA reducer: updates `state` and returns declarative [`Effect`]s.
pub(crate) fn reduce(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::Key(key) => notify::with_focus_recovery(state, |s| input::handle_key(s, key)),
        Action::Mouse(ev) => notify::with_focus_recovery(state, |s| mouse::handle_mouse(s, ev)),
        Action::Paste(text) => notify::with_focus_recovery(state, |s| {
            handle_paste(s, &text);
            Vec::new()
        }),
        Action::FocusChanged(focused) => notify::handle_focus_changed(state, focused),
        Action::Tick => {
            if !state.reduced_motion {
                state.spinner_frame = state.spinner_frame.wrapping_add(1);
            }
            Vec::new()
        }
        Action::Meet { generation, event } => {
            if generation == state.session_generation {
                return events::handle_meet_event(state, event);
            }
            Vec::new()
        }
        Action::Voice { generation, event } => {
            if generation == state.voice_generation {
                return events::handle_voice_event(state, event);
            }
            Vec::new()
        }
        Action::AudioDevicesLoaded {
            generation,
            devices,
        } => overlays::open_audio_picker_overlay(state, generation, devices),
        Action::CameraDevicesLoaded {
            generation,
            devices,
        } => overlays::open_camera_picker_overlay(state, generation, devices),
        Action::JoinRequested(raw) => {
            state.room_input = raw;
            lobby::try_join_room(state)
        }
        Action::MeetingCodeResolved { generation, result } => {
            lobby::handle_meeting_code_resolved(state, generation, result)
        }
        Action::ProfileNickLoaded(nick) => {
            if state.screen == Screen::Lobby && !state.launch.nick_edited {
                nick.as_str().clone_into(&mut state.nick_input);
            }
            Vec::new()
        }
        Action::Update(event) => update::apply_event(state, event),
        other => theme_keymap::reduce_config_action(state, other),
    }
}

pub(super) fn leave_room(state: &mut AppState) -> Vec<Effect> {
    state.reset_room();
    let mut effects = vec![Effect::DisconnectSession];
    if let Some(title_effect) = sync_window_title(state) {
        effects.push(title_effect);
    }
    effects
}

fn handle_paste(state: &mut AppState, text: &str) {
    if state.overlay != Overlay::None {
        return;
    }
    match state.screen {
        Screen::Lobby => {
            if state.lobby_field == crate::state::LobbyField::Nick {
                state.launch.nick_edited = true;
            }
            if let Some(buf) = lobby::active_lobby_buf(state) {
                kerm_tui::apply_line_paste(buf, text, false);
            }
        }
        Screen::Room if state.room_focus == RoomFocus::Chat => {
            kerm_tui::apply_composer_paste(&mut state.composer, text);
            state.completion_visibility = CompletionVisibility::Visible;
            state.input_history.reset_navigation();
        }
        Screen::Room => {}
    }
}
