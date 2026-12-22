//! Mouse click and scroll hit-testing using recorded [`crate::state::LayoutRegions`].

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use kerm_tui::{NamedPickerRegistry, hit_list_row, notify_item_at_row, scroll_help_modal};
use ratatui::layout::{Position, Rect};

use super::{Effect, lobby::try_join_room, notify, overlays, video};
use crate::state::{
    AppState, AudioPickerSection, LayoutRegions, LobbyField, Overlay, RoomFocus, Screen,
    VideoStageSource,
};

pub(super) fn handle_mouse(state: &mut AppState, ev: MouseEvent) -> Vec<Effect> {
    let pos = Position::new(ev.column, ev.row);
    let regions = state.layout.get();

    match ev.kind {
        MouseEventKind::ScrollUp => {
            handle_scroll(state, pos, regions, true);
            Vec::new()
        }
        MouseEventKind::ScrollDown => {
            handle_scroll(state, pos, regions, false);
            Vec::new()
        }
        MouseEventKind::Down(MouseButton::Left) => handle_left_click(state, pos, regions),
        _ => Vec::new(),
    }
}

fn handle_scroll(state: &mut AppState, pos: Position, regions: LayoutRegions, up: bool) {
    let delta = if up { -1 } else { 1 };
    match &mut state.overlay {
        Overlay::Help { scroll } => {
            *scroll = scroll_help_modal(*scroll, regions.help_max_scroll, up);
        }
        Overlay::ThemePicker(_) => overlays::move_theme_picker(state, delta),
        Overlay::KeymapPicker(picker) => {
            let _ = picker.move_by(delta, &state.keymap_registry);
        }
        Overlay::AudioPicker(picker) => overlays::move_audio_selection(picker, delta),
        Overlay::CameraPicker(picker) => overlays::move_camera_selection(picker, delta),
        Overlay::NotifySettings(modal) => modal.move_by(delta),
        Overlay::Update(modal) => {
            modal.scroll_by(if up { -3 } else { 3 }, regions.overlay_max_scroll);
        }
        Overlay::WhatsNew(modal) => {
            modal.scroll_by(if up { -3 } else { 3 }, regions.overlay_max_scroll);
        }
        Overlay::None if state.screen == Screen::Room => scroll_room_pane(state, pos, regions, up),
        Overlay::None => {}
    }
}

fn scroll_room_pane(state: &mut AppState, pos: Position, regions: LayoutRegions, up: bool) {
    if regions.sidebar.contains(pos) {
        if up {
            state.scroll_participants_up(3);
        } else {
            state.scroll_participants_down(3);
        }
    } else if up {
        state.scroll_chat_up(3);
    } else {
        state.scroll_chat_down(3);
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
                state.keymap.reset_pending();
                state.room_focus = RoomFocus::Chat;
                state.sync_composer_focus();
            } else if regions.participants_list.contains(pos) {
                state.keymap.reset_pending();
                state.room_focus = RoomFocus::Controls;
                state.sync_composer_focus();
                if let Some(p) = hit_list_row(
                    regions.participants_list,
                    regions.participants_scroll_offset,
                    state.participants.len(),
                    pos,
                )
                .and_then(|row| state.participants.get(row))
                {
                    if p.is_self && !state.local_media.video_muted {
                        return video::toggle_pin_source(state, VideoStageSource::LocalPreview);
                    }
                    if !p.is_self {
                        let source = VideoStageSource::Remote(p.endpoint_id.clone());
                        return video::toggle_pin_source(state, source);
                    }
                }
            } else if regions.sidebar.contains(pos) {
                state.keymap.reset_pending();
                state.room_focus = RoomFocus::Controls;
                state.sync_composer_focus();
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
        dismiss_overlay_click(state);
        return Vec::new();
    }
    match &state.overlay {
        Overlay::ThemePicker(_) => hit_named_picker(
            regions.theme_list,
            regions.theme_list_offset,
            &state.theme_registry,
            pos,
        )
        .map_or_else(Vec::new, |name| overlays::apply_theme_picker(state, &name)),
        Overlay::KeymapPicker(_) => hit_named_picker(
            regions.keymap_list,
            regions.keymap_list_offset,
            &state.keymap_registry,
            pos,
        )
        .map_or_else(Vec::new, |name| overlays::apply_keymap_picker(state, &name)),
        Overlay::AudioPicker(_) => click_audio_picker(state, pos, regions),
        Overlay::CameraPicker(_) => click_camera_picker(state, pos, regions),
        Overlay::NotifySettings(_) => click_notify_settings(state, pos, regions),
        Overlay::None | Overlay::Help { .. } | Overlay::Update(_) | Overlay::WhatsNew(_) => {
            Vec::new()
        }
    }
}

fn dismiss_overlay_click(state: &mut AppState) {
    if let Overlay::ThemePicker(picker) = &state.overlay {
        let orig = picker.original.clone();
        overlays::cancel_theme_picker(state, &orig);
    } else {
        state.overlay = Overlay::None;
        state.keymap.reset_pending();
        state.sync_composer_focus();
    }
}

fn hit_named_picker<R: NamedPickerRegistry>(
    rect: Rect,
    offset: usize,
    registry: &R,
    pos: Position,
) -> Option<String> {
    hit_list_row(rect, offset, registry.entry_count(), pos)
        .and_then(|idx| registry.entry_name_at(idx))
        .map(str::to_owned)
}

fn click_audio_picker(state: &mut AppState, pos: Position, regions: LayoutRegions) -> Vec<Effect> {
    let Overlay::AudioPicker(picker) = &mut state.overlay else {
        return Vec::new();
    };
    if let Some(idx) = hit_list_row(
        regions.audio_input_list,
        regions.audio_input_offset,
        picker.devices.inputs.len(),
        pos,
    ) {
        picker.section = AudioPickerSection::Input;
        picker.input_selected = idx;
    } else if let Some(idx) = hit_list_row(
        regions.audio_output_list,
        regions.audio_output_offset,
        picker.devices.outputs.len(),
        pos,
    ) {
        picker.section = AudioPickerSection::Output;
        picker.output_selected = idx;
    } else {
        return Vec::new();
    }
    let snapshot = picker.clone();
    overlays::apply_audio_picker(state, &snapshot)
}

fn click_camera_picker(state: &mut AppState, pos: Position, regions: LayoutRegions) -> Vec<Effect> {
    let Overlay::CameraPicker(picker) = &mut state.overlay else {
        return Vec::new();
    };
    let Some(idx) = hit_list_row(
        regions.camera_list,
        regions.camera_list_offset,
        picker.devices.len(),
        pos,
    ) else {
        return Vec::new();
    };
    picker.selected = idx;
    let snapshot = picker.clone();
    overlays::apply_camera_picker(state, &snapshot)
}

fn click_notify_settings(
    state: &mut AppState,
    pos: Position,
    regions: LayoutRegions,
) -> Vec<Effect> {
    if regions.notify_list.contains(pos)
        && let Some(idx) = notify_item_at_row(pos.y.saturating_sub(regions.notify_list.y))
    {
        if let Overlay::NotifySettings(modal) = &mut state.overlay {
            modal.select(idx);
        }
        return notify::activate_notify_settings_item(state, idx);
    }
    Vec::new()
}

fn handle_lobby_click(state: &mut AppState, pos: Position, regions: LayoutRegions) -> Vec<Effect> {
    if let Some(idx) = hit_list_row(
        regions.lobby_recent,
        regions.lobby_recent_offset,
        state.recent_rooms.len(),
        pos,
    ) && let Some(room) = state.recent_rooms.get(idx).cloned()
    {
        state.lobby_field = LobbyField::Recent;
        state.recent_selected = idx;
        state.room_input = room;
        return try_join_room(state);
    }
    Vec::new()
}
