//! Lobby keyboard navigation, input editing, and room-join validation.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_meet_rt::{DisplayName, EndpointId, extract_room_from_input};
use rust_i18n::t;

use super::Effect;
use crate::state::{AppState, LobbyField, Overlay, Screen};

pub(super) fn handle_lobby_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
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
    state.unread_below = 0;
    state.jingle_offer = None;
    vec![Effect::Connect {
        generation,
        room,
        nick,
    }]
}

pub(super) const fn active_lobby_buf(state: &mut AppState) -> Option<&mut String> {
    match state.lobby_field {
        LobbyField::Room => Some(&mut state.room_input),
        LobbyField::Nick => Some(&mut state.nick_input),
        LobbyField::Recent => None,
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
