//! Pure TEA reducer mapping keyboard, mouse, paste, and signaling [`Action`]s into [`Effect`]s.

mod composer;
mod events;
mod lobby;
mod mouse;
mod overlays;
#[cfg(test)]
mod tests;
mod video;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent};
use kerm_meet_media::{AudioDevices, CameraDeviceInfo, VideoConstraints, VoiceCommand, VoiceEvent};
use kerm_meet_rt::{DisplayName, ExtDiscoService, JingleOffer, MeetCommand, MeetEvent, RoomName};
use kerm_tui::ThemePreset;
use rust_i18n::t;

use crate::state::{AppState, AudioPickerState, CameraPickerState, Overlay, RoomFocus, Screen};

/// Inbound TEA action processed synchronously by [`reduce`].
#[derive(Debug)]
pub(crate) enum Action {
    /// Keyboard event.
    Key(KeyEvent),
    /// Mouse click or scroll event.
    Mouse(MouseEvent),
    /// Bracketed paste text.
    Paste(String),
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
}

/// Declarative side effects executed by `runtime.rs` outside the pure reducer.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Start a new XMPP/MUC/Jingle session tagged with `generation`.
    Connect {
        generation: u64,
        room: RoomName,
        nick: DisplayName,
    },
    /// Send a command to the active signaling session.
    SendMeetCommand(MeetCommand),
    /// Disconnect and abort any active signaling and voice sessions.
    DisconnectSession,
    /// Start a live `WebRTC` voice session tagged with `generation`.
    StartVoice {
        generation: u64,
        offer: JingleOffer,
        extdisco: Vec<ExtDiscoService>,
        input: Option<String>,
        output: Option<String>,
        camera: Option<String>,
        initial_muted: bool,
        initial_video_muted: bool,
        initial_video_constraints: VideoConstraints,
    },
    /// Send a command to the active voice engine.
    SendVoiceCommand(VoiceCommand),
    /// Stop the active voice engine cleanly.
    StopVoice,
    /// Enumerate local audio devices off the UI thread and open `/audio`.
    LoadAudioDevices { generation: u64 },
    /// Enumerate local webcam devices off the UI thread and open `/camera`.
    LoadCameraDevices { generation: u64 },
    /// Persist preferred audio input/output device names to `config.toml`.
    SaveAudioDevices {
        input: Option<String>,
        output: Option<String>,
    },
    /// Persist preferred local webcam device name to `config.toml`.
    SaveCameraDevice(Option<String>),
    /// Persist a newly chosen theme preset to shared `config.toml`.
    SaveTheme(ThemePreset),
}

/// Pure TEA reducer: updates `state` and returns declarative [`Effect`]s.
pub(crate) fn reduce(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::Key(key) => handle_key(state, key),
        Action::Mouse(ev) => mouse::handle_mouse(state, ev),
        Action::Paste(text) => {
            handle_paste(state, &text);
            Vec::new()
        }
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
        } => open_audio_picker(state, generation, devices),
        Action::CameraDevicesLoaded {
            generation,
            devices,
        } => open_camera_picker(state, generation, devices),
        Action::JoinRequested(raw) => {
            state.room_input = raw;
            lobby::try_join_room(state)
        }
    }
}

fn open_audio_picker(state: &mut AppState, generation: u64, devices: AudioDevices) -> Vec<Effect> {
    if generation == state.session_generation
        && state.screen == Screen::Room
        && matches!(state.overlay, Overlay::None)
    {
        state.overlay = Overlay::AudioPicker(AudioPickerState::open(
            devices,
            state.preferred_input.as_deref(),
            state.preferred_output.as_deref(),
        ));
    }
    Vec::new()
}

fn open_camera_picker(
    state: &mut AppState,
    generation: u64,
    devices: Vec<CameraDeviceInfo>,
) -> Vec<Effect> {
    if generation == state.session_generation
        && state.screen == Screen::Room
        && matches!(state.overlay, Overlay::None)
    {
        state.overlay = Overlay::CameraPicker(CameraPickerState::open(
            devices,
            state.preferred_camera.as_deref(),
        ));
    }
    Vec::new()
}

fn handle_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
        state.should_quit = true;
        return vec![Effect::DisconnectSession];
    }

    if state.overlay != Overlay::None {
        return overlays::handle_overlay_key(state, key);
    }

    if key.code == KeyCode::Char('t') && key.modifiers.contains(KeyModifiers::CONTROL) {
        state.open_theme_picker();
        return Vec::new();
    }

    match state.screen {
        Screen::Lobby => lobby::handle_lobby_key(state, key),
        Screen::Room => handle_room_key(state, key),
    }
}

fn handle_room_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
        if state.room_focus == RoomFocus::Chat {
            let dir = if key.code == KeyCode::BackTab { -1 } else { 1 };
            if composer::try_autocomplete_slash(state, dir) {
                return Vec::new();
            }
        }
        state.room_focus = match state.room_focus {
            RoomFocus::Controls => RoomFocus::Chat,
            RoomFocus::Chat => RoomFocus::Controls,
        };
        return Vec::new();
    }

    if key.code == KeyCode::PageUp {
        let max_scroll = state.layout.get().chat_max_scroll;
        state.chat_scroll_offset = state.chat_scroll_offset.saturating_add(5).min(max_scroll);
        if state.chat_scroll_offset == 0 {
            state.unread_below = 0;
        }
        return Vec::new();
    }
    if key.code == KeyCode::PageDown {
        let max_scroll = state.layout.get().chat_max_scroll;
        state.chat_scroll_offset = state.chat_scroll_offset.min(max_scroll).saturating_sub(5);
        if state.chat_scroll_offset == 0 {
            state.unread_below = 0;
        }
        return Vec::new();
    }

    match state.room_focus {
        RoomFocus::Controls => handle_room_controls_key(state, key),
        RoomFocus::Chat => composer::handle_room_chat_key(state, key),
    }
}

fn handle_room_controls_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match key.code {
        KeyCode::Char('m') => toggle_local_mic(state),
        KeyCode::Char('v') => video::set_local_camera_muted(state, !state.local_media.video_muted),
        KeyCode::Char('h') => {
            state.local_media.raised_hand = !state.local_media.raised_hand;
            vec![Effect::SendMeetCommand(MeetCommand::SetRaisedHand(
                state.local_media.raised_hand,
            ))]
        }
        KeyCode::Char('w') => video::set_video_enabled(state, !state.video_enabled),
        KeyCode::Char('n') => video::cycle_pinned_speaker(state, true),
        KeyCode::Char('p') => video::cycle_pinned_speaker(state, false),
        KeyCode::Char('a') => vec![Effect::LoadAudioDevices {
            generation: state.session_generation,
        }],
        KeyCode::Char('c') => vec![Effect::LoadCameraDevices {
            generation: state.session_generation,
        }],
        KeyCode::Char('l') => {
            state.reset_room();
            vec![Effect::DisconnectSession]
        }
        KeyCode::Char('?') => {
            state.overlay = Overlay::Help { scroll: 0 };
            Vec::new()
        }
        KeyCode::Esc => {
            state.banner = None;
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn toggle_local_mic(state: &mut AppState) -> Vec<Effect> {
    let wants_unmute = state.local_media.audio_muted;
    if wants_unmute
        && state
            .audio_status
            .as_ref()
            .is_some_and(|st| !st.has_input())
    {
        state.banner = Some(t!("error.no_mic").into_owned());
        return Vec::new();
    }
    state.local_media.audio_muted = !state.local_media.audio_muted;
    if state.local_media.audio_muted {
        state.audio_levels.local_level = 0.0;
    }
    vec![
        Effect::SendMeetCommand(MeetCommand::SetAudioMuted(state.local_media.audio_muted)),
        Effect::SendVoiceCommand(VoiceCommand::SetMuted(state.local_media.audio_muted)),
    ]
}

fn handle_paste(state: &mut AppState, text: &str) {
    let clean: String = text.chars().filter(|c| !c.is_control()).collect();
    match state.screen {
        Screen::Lobby => {
            if let Some(buf) = lobby::active_lobby_buf(state) {
                buf.push_str(&clean);
            }
        }
        Screen::Room if state.room_focus == RoomFocus::Chat => {
            state.composer.insert_str(&clean);
        }
        Screen::Room => {}
    }
}
