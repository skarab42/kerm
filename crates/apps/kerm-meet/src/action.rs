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
mod update;
#[cfg(test)]
mod update_tests;
mod video;

use crossterm::event::{KeyEvent, MouseEvent};
use kerm_core::{ReleaseInfo, UpdateCheckFrequency, UpdateEvent};
use kerm_meet_media::{
    AudioDevices, CameraDeviceInfo, VoiceCommand, VoiceEvent, VoiceSessionConfig,
};
use kerm_meet_rt::{DisplayName, MeetCommand, MeetEvent, RoomName};
use kerm_tui::{CompletionVisibility, KeymapFile, KeymapPreset, ThemeFileOutcome, ThemePalette};
use rust_i18n::t;

pub(crate) use self::notify::sync_window_title;
use crate::{
    config::MeetNotificationConfig,
    state::{AppState, AudioPickerState, CameraPickerState, Overlay, RoomFocus, Screen},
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
    /// Persist a newly chosen theme name to shared `config.toml`.
    SaveTheme(String),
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
            state.spinner_frame = state.spinner_frame.wrapping_add(1);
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
        } => open_audio_picker_overlay(state, generation, devices),
        Action::CameraDevicesLoaded {
            generation,
            devices,
        } => open_camera_picker_overlay(state, generation, devices),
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
        other => reduce_config_action(state, other),
    }
}

fn reduce_config_action(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::KeymapsReloaded(registry) => {
            let count = registry.custom_count();
            state.reload_keymaps(registry);
            state.set_info_banner(t!("keymap.reloaded", count = count).into_owned());
            Vec::new()
        }
        Action::KeymapFileResult(outcome) => apply_keymap_file_result(state, outcome),
        Action::ThemesReloaded(registry) => {
            let count = registry.custom_count();
            state.reload_themes(registry);
            state.set_info_banner(t!("theme.reloaded", count = count).into_owned());
            Vec::new()
        }
        Action::ThemeFileResult(mut outcome) => {
            let activated = if let ThemeFileOutcome::Created { name, registry, .. } = &mut outcome {
                state.theme_registry =
                    kerm_tui::ThemeRegistry::from_palette_registry(std::mem::take(registry));
                state.apply_theme_name(name);
                Some(state.theme_name.clone())
            } else {
                None
            };
            let (kind, suffix, val) = kerm_tui::theme_file_outcome_banner_parts(outcome);
            let key = format!("theme.{suffix}");
            let msg = t!(
                &key,
                path = val.as_str(),
                name = val.as_str(),
                detail = val.as_str()
            )
            .into_owned();
            if kind == kerm_tui::BannerKind::Info {
                state.set_info_banner(msg);
            } else {
                state.set_error_banner(msg);
            }
            activated.map_or_else(Vec::new, |name| vec![Effect::SaveTheme(name)])
        }
        _ => Vec::new(),
    }
}

fn apply_keymap_file_result(
    state: &mut AppState,
    outcome: kerm_tui::KeymapFileOutcome,
) -> Vec<Effect> {
    let mut created_name = None;
    let banner = kerm_tui::apply_keymap_file_outcome(outcome, |name, registry| {
        state.keymap_registry = registry;
        state.apply_keymap_name(&name);
        created_name = Some(state.keymap_name.clone());
    });
    let key = format!("keymap.{}", banner.suffix);
    let detail_str = if banner.detail.is_empty() {
        banner.value.as_str()
    } else {
        banner.detail.as_str()
    };
    let text = t!(
        &key,
        path = banner.value.as_str(),
        name = banner.value.as_str(),
        items = banner.detail.as_str(),
        sections = banner.detail.as_str(),
        detail = detail_str,
        count = banner.count
    )
    .into_owned();
    match banner.kind {
        kerm_tui::BannerKind::Info => state.set_info_banner(text),
        kerm_tui::BannerKind::Error => state.set_error_banner(text),
    }
    created_name.into_iter().map(Effect::SaveKeymap).collect()
}

pub(super) fn leave_room(state: &mut AppState) -> Vec<Effect> {
    state.reset_room();
    let mut effects = vec![Effect::DisconnectSession];
    if let Some(title_effect) = sync_window_title(state) {
        effects.push(title_effect);
    }
    effects
}

fn open_audio_picker_overlay(
    state: &mut AppState,
    generation: u64,
    devices: AudioDevices,
) -> Vec<Effect> {
    try_open_room_overlay(state, generation, |st| {
        Overlay::AudioPicker(AudioPickerState::open(
            devices,
            st.preferred_input.as_deref(),
            st.preferred_output.as_deref(),
        ))
    })
}

fn open_camera_picker_overlay(
    state: &mut AppState,
    generation: u64,
    devices: Vec<CameraDeviceInfo>,
) -> Vec<Effect> {
    try_open_room_overlay(state, generation, |st| {
        Overlay::CameraPicker(CameraPickerState::open(
            devices,
            st.preferred_camera.as_deref(),
        ))
    })
}

fn try_open_room_overlay(
    state: &mut AppState,
    generation: u64,
    build: impl FnOnce(&AppState) -> Overlay,
) -> Vec<Effect> {
    if generation == state.session_generation
        && state.screen == Screen::Room
        && matches!(state.overlay, Overlay::None)
    {
        state.keymap.reset_pending();
        state.overlay = build(state);
        state.sync_composer_focus();
    }
    Vec::new()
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
