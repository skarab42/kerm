//! Pure TEA reducer mapping keyboard, mouse, paste, and signaling [`Action`]s into [`Effect`]s.

mod composer;
mod events;
mod lobby;
mod mouse;
mod notify;
#[cfg(test)]
mod notify_tests;
mod overlays;
#[cfg(test)]
mod tests;
mod video;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent};
use kerm_meet_media::{
    AudioDeviceStatus, AudioDevices, CameraDeviceInfo, VoiceCommand, VoiceEvent, VoiceSessionConfig,
};
use kerm_meet_rt::{DisplayName, MeetCommand, MeetEvent, RoomName};
use kerm_tui::{CompletionVisibility, ComposerContext, ComposerStyle, ThemePreset};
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
    /// Persist a newly chosen theme preset to shared `config.toml`.
    SaveTheme(ThemePreset),
    /// Persist `[meet.notifications]` settings to `config.toml`.
    SaveNotifications(MeetNotificationConfig),
    /// Emit a desktop/terminal notification and/or terminal bell.
    Notify {
        title: String,
        body: String,
        desktop: bool,
        bell: bool,
    },
    /// Update the terminal window/tab title (`OSC 0`); empty string resets it.
    SetWindowTitle(String),
}

/// Pure TEA reducer: updates `state` and returns declarative [`Effect`]s.
pub(crate) fn reduce(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::Key(key) => notify::with_focus_recovery(state, |s| handle_key(s, key)),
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
        } => try_open_room_overlay(state, generation, |st| {
            Overlay::AudioPicker(AudioPickerState::open(
                devices,
                st.preferred_input.as_deref(),
                st.preferred_output.as_deref(),
            ))
        }),
        Action::CameraDevicesLoaded {
            generation,
            devices,
        } => try_open_room_overlay(state, generation, |st| {
            Overlay::CameraPicker(CameraPickerState::open(
                devices,
                st.preferred_camera.as_deref(),
            ))
        }),
        Action::JoinRequested(raw) => {
            state.room_input = raw;
            lobby::try_join_room(state)
        }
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

fn try_open_room_overlay(
    state: &mut AppState,
    generation: u64,
    build: impl FnOnce(&AppState) -> Overlay,
) -> Vec<Effect> {
    if generation == state.session_generation
        && state.screen == Screen::Room
        && matches!(state.overlay, Overlay::None)
    {
        state.overlay = build(state);
        state.sync_composer_focus();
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
            let completions = state.slash_completions();
            let placeholder = AppState::composer_placeholder();
            let focused = state.is_composer_focused();
            let mut ctx = ComposerContext {
                textarea: &mut state.composer,
                history: &mut state.input_history,
                visibility: &mut state.completion_visibility,
                style: ComposerStyle::new(&state.theme, &placeholder, focused),
            };
            if kerm_tui::handle_composer_tab_key(
                &mut ctx,
                &completions,
                key.code == KeyCode::BackTab,
            ) {
                return Vec::new();
            }
        }
        state.room_focus = match state.room_focus {
            RoomFocus::Controls => RoomFocus::Chat,
            RoomFocus::Chat => RoomFocus::Controls,
        };
        state.sync_composer_focus();
        return Vec::new();
    }

    if key.code == KeyCode::PageUp {
        state.scroll_chat_up(5);
        return Vec::new();
    }
    if key.code == KeyCode::PageDown {
        state.scroll_chat_down(5);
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
        KeyCode::Char('l') => leave_room(state),
        KeyCode::Char('?') => {
            state.overlay = Overlay::Help { scroll: 0 };
            state.sync_composer_focus();
            Vec::new()
        }
        KeyCode::Up | KeyCode::Char('k') => {
            state.scroll_participants_up(1);
            Vec::new()
        }
        KeyCode::Down | KeyCode::Char('j') => {
            state.scroll_participants_down(1);
            Vec::new()
        }
        KeyCode::End => {
            state.scroll_chat_to_bottom();
            Vec::new()
        }
        KeyCode::Esc => {
            state.clear_banner();
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn toggle_local_mic(state: &mut AppState) -> Vec<Effect> {
    if state.local_media.audio_muted {
        match state.audio_status {
            Some(AudioDeviceStatus::ListenOnly { .. }) => {
                state.set_error_banner(t!("error.no_mic").into_owned());
                return Vec::new();
            }
            Some(AudioDeviceStatus::Unavailable { .. }) => {
                state.set_error_banner(t!("error.audio_lost").into_owned());
                return Vec::new();
            }
            Some(AudioDeviceStatus::Ready { .. }) | None => {}
        }
    }
    let muted = !state.local_media.audio_muted;
    state.apply_local_audio_muted(muted);
    vec![
        Effect::SendMeetCommand(MeetCommand::SetAudioMuted(muted)),
        Effect::SendVoiceCommand(VoiceCommand::SetMuted(muted)),
    ]
}

fn handle_paste(state: &mut AppState, text: &str) {
    if state.overlay != Overlay::None {
        return;
    }
    match state.screen {
        Screen::Lobby => {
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
