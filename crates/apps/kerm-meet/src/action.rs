//! Pure TEA reducer mapping keyboard/signaling [`Action`]s into [`Effect`]s.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_meet_rt::{
    DisplayName, EndpointId, MeetCommand, MeetEvent, RoomName, extract_room_from_input,
};
use kerm_tui::ThemePreset;
use rust_i18n::t;

use crate::state::{AppState, LobbyField, RoomFocus, Screen};

/// Inbound TEA action processed synchronously by [`reduce`].
#[derive(Debug)]
pub(crate) enum Action {
    /// Keyboard event.
    Key(KeyEvent),
    /// Bracketed paste text.
    Paste(String),
    /// Periodic tick while connecting.
    Tick,
    /// Signaling event emitted by `kerm-meet-rt`.
    Meet(MeetEvent),
    /// Programmatic auto-join requested via CLI positional room argument.
    JoinRequested(String),
}

/// Declarative side-effect executed by the async runtime.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Connect to `room` as `nick` via `kerm-meet-rt`.
    Connect { room: RoomName, nick: DisplayName },
    /// Send a command to the active signaling session.
    SendMeetCommand(MeetCommand),
    /// Leave the active room and tear down the signaling session.
    DisconnectSession,
    /// Persist updated theme preset into `config.toml`.
    SaveTheme(ThemePreset),
}

/// Pure reducer: mutates `state` and returns declarative [`Effect`]s.
pub(crate) fn reduce(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::Key(key) => handle_key(state, key),
        Action::Paste(text) => {
            handle_paste(state, &text);
            Vec::new()
        }
        Action::Tick => {
            state.spinner_frame = state.spinner_frame.wrapping_add(1);
            Vec::new()
        }
        Action::Meet(ev) => {
            handle_meet_event(state, ev);
            Vec::new()
        }
        Action::JoinRequested(raw) => {
            state.room_input = raw;
            try_join_room(state)
        }
    }
}

fn handle_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
        state.should_quit = true;
        return vec![Effect::DisconnectSession];
    }

    match state.screen {
        Screen::Lobby => handle_lobby_key(state, key),
        Screen::Room => handle_room_key(state, key),
    }
}

fn handle_lobby_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    state.banner = None;
    if key.code == KeyCode::Char('n') && key.modifiers.contains(KeyModifiers::CONTROL) {
        state.room_input = format!("kerm-{}", EndpointId::generate().as_str());
        state.lobby_field = LobbyField::Room;
        return Vec::new();
    }
    match key.code {
        KeyCode::Tab => {
            state.lobby_field = match state.lobby_field {
                LobbyField::Room => LobbyField::Nick,
                LobbyField::Nick if !state.recent_rooms.is_empty() => LobbyField::Recent,
                LobbyField::Nick | LobbyField::Recent => LobbyField::Room,
            };
            Vec::new()
        }
        KeyCode::Enter => {
            if state.lobby_field == LobbyField::Recent
                && let Some(room) = state.recent_rooms.get(state.recent_selected)
            {
                state.room_input.clone_from(room);
            }
            try_join_room(state)
        }
        KeyCode::Up if state.lobby_field == LobbyField::Recent => {
            state.recent_selected = state.recent_selected.saturating_sub(1);
            Vec::new()
        }
        KeyCode::Down if state.lobby_field == LobbyField::Recent => {
            let max = state.recent_rooms.len().saturating_sub(1);
            state.recent_selected = (state.recent_selected + 1).min(max);
            Vec::new()
        }
        KeyCode::Backspace => {
            active_lobby_buf(state).map(String::pop);
            Vec::new()
        }
        KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            if let Some(buf) = active_lobby_buf(state) {
                buf.push(c);
            }
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn handle_room_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Tab {
        state.room_focus = match state.room_focus {
            RoomFocus::Controls => RoomFocus::Chat,
            RoomFocus::Chat => RoomFocus::Controls,
        };
        return Vec::new();
    }

    match state.room_focus {
        RoomFocus::Controls => handle_room_controls_key(state, key),
        RoomFocus::Chat => handle_room_chat_key(state, key),
    }
}

fn handle_room_controls_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match key.code {
        KeyCode::Char('m') => {
            state.local_media.audio_muted = !state.local_media.audio_muted;
            vec![Effect::SendMeetCommand(MeetCommand::SetAudioMuted(
                state.local_media.audio_muted,
            ))]
        }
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
        KeyCode::Char('l') => {
            state.reset_room();
            vec![Effect::DisconnectSession]
        }
        KeyCode::Esc => {
            state.banner = None;
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn handle_room_chat_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc => {
            state.chat_input.clear();
            state.banner = None;
            Vec::new()
        }
        KeyCode::Backspace => {
            state.chat_input.pop();
            Vec::new()
        }
        KeyCode::Enter => submit_chat_input(state),
        KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            state.chat_input.push(c);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn submit_chat_input(state: &mut AppState) -> Vec<Effect> {
    let text = state.chat_input.trim().to_owned();
    state.chat_input.clear();
    if text.is_empty() {
        return Vec::new();
    }
    if let Some(cmd) = text.strip_prefix('/') {
        return handle_slash_command(state, cmd);
    }
    vec![Effect::SendMeetCommand(MeetCommand::SendChat(text))]
}

fn handle_slash_command(state: &mut AppState, raw: &str) -> Vec<Effect> {
    let mut parts = raw.split_whitespace();
    let Some(name) = parts.next() else {
        return Vec::new();
    };
    match name {
        "quit" | "q" => {
            state.should_quit = true;
            vec![Effect::DisconnectSession]
        }
        "leave" => {
            state.reset_room();
            vec![Effect::DisconnectSession]
        }
        "theme" => {
            let arg = parts.next().unwrap_or_default();
            if let Some(preset) = ThemePreset::parse_name(arg) {
                state.set_theme(preset);
                state.banner = None;
                vec![Effect::SaveTheme(preset)]
            } else {
                state.banner = Some(
                    t!(
                        "error.unknown_theme",
                        themes = ThemePreset::available_names()
                    )
                    .into_owned(),
                );
                Vec::new()
            }
        }
        _ => {
            state.banner = Some(t!("error.unknown_command").into_owned());
            Vec::new()
        }
    }
}

fn try_join_room(state: &mut AppState) -> Vec<Effect> {
    let Ok(room) = extract_room_from_input(&state.room_input) else {
        state.banner = Some(t!("error.invalid_room").into_owned());
        return Vec::new();
    };
    let Ok(nick) = DisplayName::parse(&state.nick_input) else {
        state.banner = Some(t!("error.invalid_nick").into_owned());
        return Vec::new();
    };

    state.banner = None;
    state.screen = Screen::Room;
    state.active_room = Some(room.as_str().to_owned());
    state.participants.clear();
    state.messages.clear();
    state.jingle_offer = None;
    vec![Effect::Connect { room, nick }]
}

fn handle_meet_event(state: &mut AppState, event: MeetEvent) {
    match event {
        MeetEvent::ConnectionChanged(conn) => state.connection = conn,
        MeetEvent::JoinedRoom { room, .. } => {
            state.active_room = Some(room.clone());
            state.recent_rooms.retain(|r| r != &room);
            state.recent_rooms.insert(0, room);
        }
        MeetEvent::ParticipantUpserted(p) => state.upsert_participant(p),
        MeetEvent::ParticipantLeft { endpoint_id } => state.remove_participant(&endpoint_id),
        MeetEvent::MessageReceived(msg) => state.messages.push(msg),
        MeetEvent::JingleOfferReceived(offer) => state.jingle_offer = Some(offer),
        MeetEvent::Error(err) => state.banner = Some(err),
        MeetEvent::ExtDiscoServices(_) => {}
    }
}

fn handle_paste(state: &mut AppState, text: &str) {
    let clean: String = text.chars().filter(|c| !c.is_control()).collect();
    match state.screen {
        Screen::Lobby => {
            if let Some(buf) = active_lobby_buf(state) {
                buf.push_str(&clean);
            }
        }
        Screen::Room if state.room_focus == RoomFocus::Chat => {
            state.chat_input.push_str(&clean);
        }
        Screen::Room => {}
    }
}

const fn active_lobby_buf(state: &mut AppState) -> Option<&mut String> {
    match state.lobby_field {
        LobbyField::Room => Some(&mut state.room_input),
        LobbyField::Nick => Some(&mut state.nick_input),
        LobbyField::Recent => None,
    }
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use kerm_meet_rt::MeetCommand;
    use kerm_tui::ThemePreset;

    use super::{Action, Effect, reduce};
    use crate::state::{AppState, RoomFocus, Screen};

    #[test]
    fn lobby_join_validates_and_emits_connect_effect() {
        let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
        state.room_input = "https://kmeet.infomaniak.com/standup-dev".to_owned();
        let effects = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        );
        assert_eq!(state.screen, Screen::Room);
        assert_eq!(state.active_room.as_deref(), Some("standup-dev"));
        assert_eq!(effects.len(), 1);
        assert!(matches!(effects[0], Effect::Connect { .. }));
    }

    #[test]
    fn room_controls_toggle_mic_cam_hand_and_emit_commands() {
        let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
        state.screen = Screen::Room;
        state.room_focus = RoomFocus::Controls;

        let e1 = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE)),
        );
        assert!(!state.local_media.audio_muted);
        assert_eq!(
            e1,
            vec![Effect::SendMeetCommand(MeetCommand::SetAudioMuted(false))]
        );

        let e2 = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE)),
        );
        assert!(state.local_media.raised_hand);
        assert_eq!(
            e2,
            vec![Effect::SendMeetCommand(MeetCommand::SetRaisedHand(true))]
        );
    }
}
