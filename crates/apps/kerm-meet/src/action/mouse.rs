//! Mouse click and scroll hit-testing using recorded [`crate::state::LayoutRegions`].

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use kerm_tui::ThemePreset;
use ratatui::layout::Position;

use super::{Effect, lobby::try_join_room, video};
use crate::state::{
    AppState, LOCAL_PREVIEW_ENDPOINT, LayoutRegions, LobbyField, Overlay, RoomFocus, Screen,
};

pub(super) fn handle_mouse(state: &mut AppState, ev: MouseEvent) -> Vec<Effect> {
    let pos = Position::new(ev.column, ev.row);
    let regions = state.layout.get();

    match ev.kind {
        MouseEventKind::ScrollUp => {
            handle_scroll(state, regions, true);
            Vec::new()
        }
        MouseEventKind::ScrollDown => {
            handle_scroll(state, regions, false);
            Vec::new()
        }
        MouseEventKind::Down(MouseButton::Left) => handle_left_click(state, pos, regions),
        _ => Vec::new(),
    }
}

fn handle_scroll(state: &mut AppState, regions: LayoutRegions, up: bool) {
    match state.overlay {
        Overlay::Help { scroll } => {
            let next = if up {
                scroll.saturating_sub(3)
            } else {
                scroll.saturating_add(3).min(regions.help_max_scroll)
            };
            state.overlay = Overlay::Help { scroll: next };
        }
        Overlay::None if state.screen == Screen::Room => {
            let max_scroll = regions.chat_max_scroll;
            state.chat_scroll_offset = if up {
                state.chat_scroll_offset.saturating_add(3).min(max_scroll)
            } else {
                state.chat_scroll_offset.min(max_scroll).saturating_sub(3)
            };
            if state.chat_scroll_offset == 0 {
                state.unread_below = 0;
            }
        }
        Overlay::ThemePicker(_)
        | Overlay::AudioPicker(_)
        | Overlay::CameraPicker(_)
        | Overlay::None => {}
    }
}

fn handle_left_click(state: &mut AppState, pos: Position, regions: LayoutRegions) -> Vec<Effect> {
    if state.overlay != Overlay::None {
        return handle_overlay_click(state, pos, regions);
    }

    match state.screen {
        Screen::Lobby => handle_lobby_click(state, pos, regions),
        Screen::Room => {
            if regions.composer.contains(pos) || regions.chat_area.contains(pos) {
                state.room_focus = RoomFocus::Chat;
            } else if regions.participants_list.contains(pos) {
                state.room_focus = RoomFocus::Controls;
                let row = usize::from(pos.y.saturating_sub(regions.participants_list.y));
                if let Some(p) = state.participants.get(row) {
                    if p.is_self && !state.local_media.video_muted {
                        return video::toggle_pin_endpoint(state, LOCAL_PREVIEW_ENDPOINT);
                    }
                    if !p.is_self {
                        let ep = p.endpoint_id.clone();
                        return video::toggle_pin_endpoint(state, &ep);
                    }
                }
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
    regions: LayoutRegions,
) -> Vec<Effect> {
    if !regions.overlay_modal.contains(pos) || regions.modal_cancel_btn.contains(pos) {
        if let Overlay::ThemePicker(picker) = &state.overlay {
            let orig = picker.original;
            state.set_theme(orig);
        }
        state.overlay = Overlay::None;
        return Vec::new();
    }
    if matches!(state.overlay, Overlay::ThemePicker(_)) && regions.theme_list.contains(pos) {
        let idx = usize::from(pos.y.saturating_sub(regions.theme_list.y));
        if let Some(&preset) = ThemePreset::ALL.get(idx) {
            state.set_theme(preset);
            state.overlay = Overlay::None;
            return vec![Effect::SaveTheme(preset)];
        }
    }
    Vec::new()
}

fn handle_lobby_click(state: &mut AppState, pos: Position, regions: LayoutRegions) -> Vec<Effect> {
    let recent_rect = regions.lobby_recent;
    if recent_rect.contains(pos) {
        let row = usize::from(pos.y.saturating_sub(recent_rect.y));
        let idx = regions.lobby_recent_offset.saturating_add(row);
        if let Some(room) = state.recent_rooms.get(idx).cloned() {
            state.lobby_field = LobbyField::Recent;
            state.recent_selected = idx;
            state.room_input = room;
            return try_join_room(state);
        }
    }
    Vec::new()
}
