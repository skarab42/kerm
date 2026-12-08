//! Pure TEA reducer mapping keyboard, mouse, paste, and signaling [`Action`]s into [`Effect`]s.

mod composer;
mod lobby;
mod mouse;
mod overlays;
#[cfg(test)]
mod tests;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent};
use kerm_meet_media::{AudioDevices, AudioLevelSnapshot, VoiceCommand, VoiceEvent, VoiceState};
use kerm_meet_rt::{DisplayName, ExtDiscoService, JingleOffer, MeetCommand, MeetEvent, RoomName};
use kerm_tui::ThemePreset;
use rust_i18n::t;

use crate::state::{AppState, AudioPickerState, Overlay, RoomFocus, Screen};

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
        initial_muted: bool,
    },
    /// Send a command to the active voice engine.
    SendVoiceCommand(VoiceCommand),
    /// Stop the active voice engine cleanly.
    StopVoice,
    /// Enumerate local audio devices off the UI thread and open `/audio`.
    LoadAudioDevices { generation: u64 },
    /// Persist preferred audio input/output device names to `config.toml`.
    SaveAudioDevices {
        input: Option<String>,
        output: Option<String>,
    },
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
                return handle_meet_event(state, event);
            }
            Vec::new()
        }
        Action::Voice { generation, event } => {
            if generation == state.session_generation {
                return handle_voice_event(state, event);
            }
            Vec::new()
        }
        Action::AudioDevicesLoaded {
            generation,
            devices,
        } => {
            if generation == state.session_generation
                && state.screen == Screen::Room
                && matches!(state.overlay, Overlay::None)
            {
                let picker = AudioPickerState::open(
                    devices,
                    state.preferred_input.as_deref(),
                    state.preferred_output.as_deref(),
                );
                state.overlay = Overlay::AudioPicker(picker);
            }
            Vec::new()
        }
        Action::JoinRequested(raw) => {
            state.room_input = raw;
            lobby::try_join_room(state)
        }
    }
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
        KeyCode::Char('v') => {
            state.local_media.video_muted = !state.local_media.video_muted;
            vec![Effect::SendMeetCommand(MeetCommand::SetVideoMuted(
                state.local_media.video_muted,
            ))]
        }
        KeyCode::Char('h') => {
            state.local_media.raised_hand = !state.local_media.raised_hand;
            vec![Effect::SendMeetCommand(MeetCommand::SetRaisedHand(
                state.local_media.raised_hand,
            ))]
        }
        KeyCode::Char('a') => vec![Effect::LoadAudioDevices {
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

fn handle_meet_event(state: &mut AppState, event: MeetEvent) -> Vec<Effect> {
    match event {
        MeetEvent::ConnectionChanged(conn) => state.connection = conn,
        MeetEvent::JoinedRoom { room, .. } => {
            state.active_room = Some(room.clone());
            state.recent_rooms.retain(|r| r != &room);
            state.recent_rooms.insert(0, room);
        }
        MeetEvent::ExtDiscoServices(services) => state.extdisco = services,
        MeetEvent::ParticipantUpserted(p) => state.upsert_participant(p),
        MeetEvent::ParticipantLeft { endpoint_id } => {
            state.audio_levels.remote_levels.remove(&endpoint_id);
            state.remove_participant(&endpoint_id);
        }
        MeetEvent::MessageReceived(msg) => {
            if state.chat_scroll_offset > 0 {
                state.unread_below = state.unread_below.saturating_add(1);
            }
            state.messages.push(msg);
        }
        MeetEvent::JingleOfferReceived(offer) => {
            return handle_jingle_offer(state, offer);
        }
        MeetEvent::JingleSourcesAdded(update) => {
            if state.is_active_jingle_sid(&update.sid) {
                return vec![Effect::SendVoiceCommand(VoiceCommand::SourcesAdded(update))];
            }
        }
        MeetEvent::JingleSourcesRemoved(update) => {
            if state.is_active_jingle_sid(&update.sid) {
                return vec![Effect::SendVoiceCommand(VoiceCommand::SourcesRemoved(
                    update,
                ))];
            }
        }
        MeetEvent::JingleTerminated { sid } => {
            if state.is_active_jingle_sid(&sid) {
                state.jingle_offer = None;
                state.voice_state = VoiceState::Disconnected;
                state.audio_levels = AudioLevelSnapshot::default();
                return vec![Effect::StopVoice];
            }
        }
        MeetEvent::Error(err) => state.banner = Some(err),
    }
    Vec::new()
}

fn handle_jingle_offer(state: &mut AppState, offer: JingleOffer) -> Vec<Effect> {
    state.jingle_offer = Some(offer.clone());
    state.voice_state = VoiceState::Connecting;
    vec![Effect::StartVoice {
        generation: state.session_generation,
        offer,
        extdisco: state.extdisco.clone(),
        input: state.preferred_input.clone(),
        output: state.preferred_output.clone(),
        initial_muted: state.local_media.audio_muted,
    }]
}

fn handle_voice_event(state: &mut AppState, event: VoiceEvent) -> Vec<Effect> {
    match event {
        VoiceEvent::JingleAnswerReady(answer) => {
            return vec![Effect::SendMeetCommand(MeetCommand::SendJingleAccept(
                answer,
            ))];
        }
        VoiceEvent::StateChanged(voice_state) => {
            state.voice_state = voice_state;
            if matches!(voice_state, VoiceState::Disconnected) {
                state.audio_levels = AudioLevelSnapshot::default();
            }
        }
        VoiceEvent::DeviceStatusChanged(status) => {
            let no_input = !status.has_input();
            state.audio_status = Some(status);
            if no_input && !state.local_media.audio_muted {
                state.local_media.audio_muted = true;
                state.audio_levels.local_level = 0.0;
                return vec![
                    Effect::SendMeetCommand(MeetCommand::SetAudioMuted(true)),
                    Effect::SendVoiceCommand(VoiceCommand::SetMuted(true)),
                ];
            }
        }
        VoiceEvent::LevelsUpdated(levels) => state.audio_levels = levels,
        VoiceEvent::Error(err) => state.banner = Some(err),
    }
    Vec::new()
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
