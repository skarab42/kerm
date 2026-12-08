//! Mouse click and scroll hit-testing using recorded [`crate::state::LayoutRegions`].

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use kerm_tui::ThemePreset;
use ratatui::layout::{Position, Rect};

use super::{Effect, lobby::try_join_room};
use crate::state::{AppState, LobbyField, Overlay, RoomFocus, Screen};

pub(super) fn handle_mouse(state: &mut AppState, ev: MouseEvent) -> Vec<Effect> {
    let pos = Position::new(ev.column, ev.row);
    let regions = state.layout.get();

    match ev.kind {
        MouseEventKind::ScrollUp if state.screen == Screen::Room => {
            state.chat_scroll_offset = state.chat_scroll_offset.saturating_add(3);
            Vec::new()
        }
        MouseEventKind::ScrollDown if state.screen == Screen::Room => {
            state.chat_scroll_offset = state.chat_scroll_offset.saturating_sub(3);
            if state.chat_scroll_offset == 0 {
                state.unread_below = 0;
            }
            Vec::new()
        }
        MouseEventKind::Down(MouseButton::Left) => handle_left_click(state, pos, regions),
        _ => Vec::new(),
    }
}

fn handle_left_click(
    state: &mut AppState,
    pos: Position,
    regions: crate::state::LayoutRegions,
) -> Vec<Effect> {
    if state.overlay != Overlay::None {
        return handle_overlay_click(state, pos, regions);
    }

    match state.screen {
        Screen::Lobby => handle_lobby_click(state, pos, regions.lobby_recent),
        Screen::Room => {
            if regions.composer.contains(pos) || regions.chat_area.contains(pos) {
                state.room_focus = RoomFocus::Chat;
            } else if regions.sidebar.contains(pos) {
                state.room_focus = RoomFocus::Controls;
            }
            Vec::new()
        }
    }
}

fn handle_overlay_click(
    state: &mut AppState,
    pos: Position,
    regions: crate::state::LayoutRegions,
) -> Vec<Effect> {
    if !regions.overlay_modal.contains(pos) || regions.modal_cancel_btn.contains(pos) {
        if let Overlay::ThemePicker(picker) = state.overlay {
            state.set_theme(picker.original);
        }
        state.overlay = Overlay::None;
        return Vec::new();
    }
    if let Overlay::ThemePicker(_) = state.overlay
        && regions.theme_list.contains(pos)
    {
        let idx = usize::from(pos.y.saturating_sub(regions.theme_list.y));
        if let Some(&preset) = ThemePreset::ALL.get(idx) {
            state.set_theme(preset);
            state.overlay = Overlay::None;
            return vec![Effect::SaveTheme(preset)];
        }
    }
    Vec::new()
}

fn handle_lobby_click(state: &mut AppState, pos: Position, recent_rect: Rect) -> Vec<Effect> {
    if recent_rect.contains(pos) {
        let idx = usize::from(pos.y.saturating_sub(recent_rect.y));
        if let Some(room) = state.recent_rooms.get(idx).cloned() {
            state.lobby_field = LobbyField::Recent;
            state.recent_selected = idx;
            state.room_input = room;
            return try_join_room(state);
        }
    }
    Vec::new()
}
