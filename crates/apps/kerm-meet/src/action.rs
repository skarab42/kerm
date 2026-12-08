//! Pure TEA reducer mapping keyboard, mouse, paste, and signaling [`Action`]s into [`Effect`]s.

mod mouse;
mod overlays;
#[cfg(test)]
mod tests;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent};
use kerm_meet_rt::{
    DisplayName, EndpointId, MeetCommand, MeetEvent, RoomName, extract_room_from_input,
};
use kerm_tui::ThemePreset;
use rust_i18n::t;

use crate::state::{AppState, LobbyField, Overlay, RoomFocus, Screen};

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
    /// Programmatic auto-join requested via CLI positional room argument.
    JoinRequested(String),
}

/// Declarative side-effect executed by the async runtime.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Connect to `room` as `nick` under `generation` via `kerm-meet-rt`.
    Connect {
        generation: u64,
        room: RoomName,
        nick: DisplayName,
    },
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
                handle_meet_event(state, event);
            }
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

    if state.overlay != Overlay::None {
        return overlays::handle_overlay_key(state, key);
    }

    match state.screen {
        Screen::Lobby => handle_lobby_key(state, key),
        Screen::Room => handle_room_key(state, key),
    }
}

fn handle_lobby_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Esc {
        state.banner = None;
        return Vec::new();
    }
    if key.code == KeyCode::Char('n') && key.modifiers.contains(KeyModifiers::CONTROL) {
        state.room_input = format!("kerm-{}", EndpointId::generate().as_str());
        state.lobby_field = LobbyField::Room;
        state.banner = None;
        return Vec::new();
    }
    if key.code == KeyCode::Char('t') && key.modifiers.contains(KeyModifiers::CONTROL) {
        state.open_theme_picker();
        return Vec::new();
    }
    handle_lobby_navigation(state, key)
}

fn handle_lobby_navigation(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match key.code {
        KeyCode::Tab => {
            state.lobby_field = next_lobby_field(state.lobby_field, !state.recent_rooms.is_empty());
            Vec::new()
        }
        KeyCode::BackTab => {
            state.lobby_field = prev_lobby_field(state.lobby_field, !state.recent_rooms.is_empty());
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
        KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            if let Some(buf) = active_lobby_buf(state) {
                buf.clear();
            }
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
    if matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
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
        KeyCode::Char('?') => {
            state.overlay = Overlay::Help { scroll: 0 };
            Vec::new()
        }
        KeyCode::PageUp => {
            state.chat_scroll_offset = state.chat_scroll_offset.saturating_add(5);
            Vec::new()
        }
        KeyCode::PageDown => {
            state.chat_scroll_offset = state.chat_scroll_offset.saturating_sub(5);
            Vec::new()
        }
        KeyCode::Esc => {
            state.banner = None;
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn handle_room_chat_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Esc {
        if state.banner.take().is_none() {
            state.clear_composer();
        }
        return Vec::new();
    }
    let is_newline = (key.code == KeyCode::Enter
        && (key.modifiers.contains(KeyModifiers::SHIFT)
            || key.modifiers.contains(KeyModifiers::ALT)))
        || (key.code == KeyCode::Char('j') && key.modifiers.contains(KeyModifiers::CONTROL));
    if is_newline {
        state.composer.insert_newline();
        return Vec::new();
    }
    if key.code == KeyCode::Enter {
        return submit_chat_input(state);
    }
    state.composer.input(key);
    Vec::new()
}

fn submit_chat_input(state: &mut AppState) -> Vec<Effect> {
    let raw = state.composer_text();
    let text = raw.trim().to_owned();
    state.clear_composer();
    if text.is_empty() {
        return Vec::new();
    }
    if let Some(escaped) = text.strip_prefix("//") {
        let body = format!("/{escaped}");
        return vec![Effect::SendMeetCommand(MeetCommand::SendChat(body))];
    }
    if let Some(cmd) = text.strip_prefix('/') {
        return handle_slash_command(state, cmd);
    }
    state.chat_scroll_offset = 0;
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
        "help" | "?" => {
            state.overlay = Overlay::Help { scroll: 0 };
            Vec::new()
        }
        "theme" => handle_theme_command(state, parts.next()),
        _ => {
            state.banner = Some(t!("error.unknown_command").into_owned());
            Vec::new()
        }
    }
}

fn handle_theme_command(state: &mut AppState, arg: Option<&str>) -> Vec<Effect> {
    let Some(name) = arg else {
        state.open_theme_picker();
        return Vec::new();
    };
    if let Some(preset) = ThemePreset::parse_name(name) {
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

pub(super) fn try_join_room(state: &mut AppState) -> Vec<Effect> {
    let Ok(room) = extract_room_from_input(&state.room_input) else {
        state.banner = Some(t!("error.invalid_room").into_owned());
        return Vec::new();
    };
    let Ok(nick) = DisplayName::parse(&state.nick_input) else {
        state.banner = Some(t!("error.invalid_nick").into_owned());
        return Vec::new();
    };

    state.session_generation = state.session_generation.wrapping_add(1);
    let generation = state.session_generation;
    state.banner = None;
    state.overlay = Overlay::None;
    state.screen = Screen::Room;
    state.active_room = Some(room.as_str().to_owned());
    state.participants.clear();
    state.messages.clear();
    state.chat_scroll_offset = 0;
    state.jingle_offer = None;
    vec![Effect::Connect {
        generation,
        room,
        nick,
    }]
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
            state.composer.insert_str(&clean);
        }
        Screen::Room => {}
    }
}

const fn next_lobby_field(cur: LobbyField, has_recent: bool) -> LobbyField {
    match cur {
        LobbyField::Room => LobbyField::Nick,
        LobbyField::Nick if has_recent => LobbyField::Recent,
        LobbyField::Nick | LobbyField::Recent => LobbyField::Room,
    }
}

const fn prev_lobby_field(cur: LobbyField, has_recent: bool) -> LobbyField {
    match cur {
        LobbyField::Room if has_recent => LobbyField::Recent,
        LobbyField::Room | LobbyField::Recent => LobbyField::Nick,
        LobbyField::Nick => LobbyField::Room,
    }
}

const fn active_lobby_buf(state: &mut AppState) -> Option<&mut String> {
    match state.lobby_field {
        LobbyField::Room => Some(&mut state.room_input),
        LobbyField::Nick => Some(&mut state.nick_input),
        LobbyField::Recent => None,
    }
}
