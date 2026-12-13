//! Lobby keyboard navigation, input editing, and room-join validation.

use crossterm::event::KeyEvent;
use kerm_meet_rt::{DisplayName, EndpointId, extract_room_from_input};
use kerm_tui::{CommonNavAction, DispatchOutcome, is_bare_printable_char};
use rust_i18n::t;

use super::Effect;
use crate::{
    keymap::MeetLobbyAction,
    state::{AppState, LobbyField},
};

pub(super) const fn cycle_lobby_field(state: &mut AppState, reverse: bool) {
    let has_recent = !state.recent_rooms.is_empty();
    state.lobby_field = if reverse {
        prev_lobby_field(state.lobby_field, has_recent)
    } else {
        next_lobby_field(state.lobby_field, has_recent)
    };
}

pub(super) fn handle_lobby_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match state.keymap.lobby.dispatch(key) {
        DispatchOutcome::Matched(MeetLobbyAction::RandomRoom) => {
            state.room_input = format!("kerm-{}", EndpointId::generate().as_str());
            state.lobby_field = LobbyField::Room;
            state.clear_banner();
            return Vec::new();
        }
        DispatchOutcome::Pending(_) => return Vec::new(),
        DispatchOutcome::Unmatched => {}
    }
    if state.lobby_field == LobbyField::Recent {
        return handle_recent_list_key(state, key);
    }
    if state.keymap.common.nav.is_pending() || !is_bare_printable_char(key) {
        match state.keymap.common.nav.dispatch(key) {
            DispatchOutcome::Matched(CommonNavAction::Confirm) => return try_join_room(state),
            DispatchOutcome::Pending(_) => return Vec::new(),
            _ => {}
        }
    }
    if let Some(buf) = active_lobby_buf(state) {
        kerm_tui::apply_line_key(buf, key);
    }
    Vec::new()
}

fn handle_recent_list_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match state.keymap.common.nav.dispatch(key) {
        DispatchOutcome::Matched(CommonNavAction::Confirm) => {
            if let Some(room) = state.recent_rooms.get(state.recent_selected) {
                state.room_input.clone_from(room);
            }
            try_join_room(state)
        }
        DispatchOutcome::Matched(CommonNavAction::MoveUp) => {
            state.recent_selected = state.recent_selected.saturating_sub(1);
            Vec::new()
        }
        DispatchOutcome::Matched(CommonNavAction::MoveDown) => {
            let max = state.recent_rooms.len().saturating_sub(1);
            state.recent_selected = (state.recent_selected + 1).min(max);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

pub(super) fn try_join_room(state: &mut AppState) -> Vec<Effect> {
    let Ok(room) = extract_room_from_input(&state.room_input) else {
        state.set_error_banner(t!("error.invalid_room").into_owned());
        return Vec::new();
    };
    let Ok(nick) = DisplayName::parse(&state.nick_input) else {
        state.set_error_banner(t!("error.invalid_nick").into_owned());
        return Vec::new();
    };

    let generation = state.begin_room_join(room.as_str().to_owned());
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
