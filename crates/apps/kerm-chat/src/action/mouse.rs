//! Cross-platform mouse hit-testing for pane focus, channel selection, scrolling, and modals.

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use kerm_chat_api::models::user::PresenceState;
use kerm_tui::ThemePreset;
use ratatui::layout::{Position, Rect};

use super::{
    Effect,
    input::maybe_prefetch_older_posts,
    overlays::{
        cancel_theme_picker, confirm_delete_post, confirm_status_picker, confirm_theme_picker,
        confirm_workspace_picker, move_status_picker, move_switcher_selection, move_theme_picker,
        move_workspace_picker,
    },
    reactions::{confirm_reaction_picker, move_reaction_picker},
    thread::maybe_prefetch_older_thread_posts,
    workspace::{maybe_emit_read_receipt, open_selected_channel, open_thread_from_summary},
};
use crate::state::{AppState, FocusPane, Overlay, Screen, SidebarRow};

/// Number of rendered lines scrolled per mouse wheel notch over the message stream.
const MOUSE_SCROLL_LINES: u16 = 3;

pub(super) fn handle_mouse(state: &mut AppState, event: MouseEvent) -> Vec<Effect> {
    if !matches!(state.screen, Screen::Chat) {
        return Vec::new();
    }

    let pos = Position::new(event.column, event.row);
    if state.overlay != Overlay::None {
        return handle_overlay_mouse(state, event.kind, pos);
    }

    match event.kind {
        MouseEventKind::Down(MouseButton::Left) => handle_chat_click(state, pos),
        MouseEventKind::ScrollUp => handle_chat_scroll(state, pos, true),
        MouseEventKind::ScrollDown => handle_chat_scroll(state, pos, false),
        _ => Vec::new(),
    }
}

fn handle_overlay_mouse(state: &mut AppState, kind: MouseEventKind, pos: Position) -> Vec<Effect> {
    let regions = state.layout.get();
    match kind {
        MouseEventKind::Down(MouseButton::Left) => {
            if !contains(regions.overlay_modal, pos) || contains(regions.modal_cancel_btn, pos) {
                if matches!(state.overlay, Overlay::ThemePicker(_)) {
                    cancel_theme_picker(state);
                } else {
                    state.overlay = Overlay::None;
                    state.sync_composer_focus();
                }
                return Vec::new();
            }
            if contains(regions.modal_confirm_btn, pos) {
                return confirm_delete_post(state);
            }
            match state.overlay {
                Overlay::QuickSwitcher(_) => handle_switcher_click(state, pos),
                Overlay::ThemePicker(_) => handle_theme_picker_click(state, pos),
                Overlay::StatusPicker(_) => handle_status_picker_click(state, pos),
                Overlay::WorkspacePicker(_) => handle_workspace_picker_click(state, pos),
                Overlay::ReactionPicker(_) => handle_reaction_picker_click(state, pos),
                Overlay::Help
                | Overlay::DeleteConfirm(_)
                | Overlay::MediaPreview(_)
                | Overlay::None => Vec::new(),
            }
        }
        MouseEventKind::ScrollUp => {
            scroll_overlay(state, -1);
            Vec::new()
        }
        MouseEventKind::ScrollDown => {
            scroll_overlay(state, 1);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn scroll_overlay(state: &mut AppState, dir: isize) {
    match state.overlay {
        Overlay::QuickSwitcher(_) => move_switcher_selection(state, dir),
        Overlay::ThemePicker(_) => move_theme_picker(state, dir),
        Overlay::StatusPicker(_) => move_status_picker(state, dir),
        Overlay::WorkspacePicker(_) => move_workspace_picker(state, dir),
        Overlay::ReactionPicker(_) => move_reaction_picker(state, dir),
        Overlay::MediaPreview(_) => {
            super::media::scroll_media_preview(state, if dir < 0 { -3 } else { 3 });
        }
        Overlay::Help => {
            let max_scroll = state.layout.get().help_max_scroll;
            if dir < 0 {
                state.help_scroll = state.help_scroll.saturating_sub(3);
            } else {
                state.help_scroll = state.help_scroll.saturating_add(3).min(max_scroll);
            }
        }
        Overlay::DeleteConfirm(_) | Overlay::None => {}
    }
}

fn handle_reaction_picker_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let regions = state.layout.get();
    if !contains(regions.reaction_list, pos) {
        return Vec::new();
    }
    let idx = regions.reaction_offset + usize::from(pos.y.saturating_sub(regions.reaction_list.y));
    if let Overlay::ReactionPicker(rp) = &mut state.overlay {
        rp.selected = idx;
        return confirm_reaction_picker(state);
    }
    Vec::new()
}

fn handle_workspace_picker_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let regions = state.layout.get();
    if !contains(regions.workspace_list, pos) {
        return Vec::new();
    }
    let idx =
        regions.workspace_offset + usize::from(pos.y.saturating_sub(regions.workspace_list.y));
    if idx >= state.servers.len() {
        return Vec::new();
    }
    if let Overlay::WorkspacePicker(mut picker) = state.overlay {
        picker.selected = idx;
        state.overlay = Overlay::WorkspacePicker(picker);
        return confirm_workspace_picker(state);
    }
    Vec::new()
}

fn handle_status_picker_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let regions = state.layout.get();
    if !contains(regions.status_list, pos) {
        return Vec::new();
    }
    let idx = usize::from(pos.y.saturating_sub(regions.status_list.y));
    if idx >= PresenceState::STANDARD.len() {
        return Vec::new();
    }
    if let Overlay::StatusPicker(mut picker) = state.overlay {
        picker.selected = idx;
        state.overlay = Overlay::StatusPicker(picker);
        return confirm_status_picker(state);
    }
    Vec::new()
}

fn handle_theme_picker_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let regions = state.layout.get();
    if !contains(regions.theme_list, pos) {
        return Vec::new();
    }
    let idx = usize::from(pos.y.saturating_sub(regions.theme_list.y));
    if idx >= ThemePreset::ALL.len() {
        return Vec::new();
    }
    if let Overlay::ThemePicker(mut picker) = state.overlay {
        picker.selected = idx;
        state.overlay = Overlay::ThemePicker(picker);
        return confirm_theme_picker(state);
    }
    Vec::new()
}

fn handle_switcher_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let regions = state.layout.get();
    if !contains(regions.switcher_list, pos) {
        return Vec::new();
    }
    let idx = regions.switcher_offset + usize::from(pos.y.saturating_sub(regions.switcher_list.y));
    let target_id = match &state.overlay {
        Overlay::QuickSwitcher(sw) => state
            .filtered_switcher_entries(&sw.query)
            .get(idx)
            .map(|entry| entry.channel.id),
        Overlay::Help
        | Overlay::ThemePicker(_)
        | Overlay::StatusPicker(_)
        | Overlay::WorkspacePicker(_)
        | Overlay::DeleteConfirm(_)
        | Overlay::ReactionPicker(_)
        | Overlay::MediaPreview(_)
        | Overlay::None => None,
    };
    let Some(channel_id) = target_id else {
        return Vec::new();
    };
    state.overlay = Overlay::None;
    state.select_channel_by_id(channel_id);
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    open_selected_channel(state)
}

fn handle_chat_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let regions = state.layout.get();
    if contains(regions.thread_close_btn, pos) {
        state.close_thread();
        return Vec::new();
    }
    if contains(regions.sidebar_list, pos) {
        return handle_sidebar_click(state, pos);
    }
    if contains(regions.sidebar, pos) {
        set_focus(state, FocusPane::Sidebar);
    } else if contains(regions.messages, pos) {
        set_focus(state, FocusPane::Messages);
        if contains(regions.messages_stream, pos) {
            state.select_post_at_screen_row(pos.y);
        }
    } else if contains(regions.composer, pos) {
        set_focus(state, FocusPane::Composer);
    } else if contains(regions.thread_composer, pos) {
        set_focus(state, FocusPane::ThreadComposer);
    } else if contains(regions.thread_area, pos) {
        set_focus(state, FocusPane::ThreadMessages);
        if contains(regions.thread_stream, pos) {
            state.select_thread_post_at_screen_row(pos.y);
        }
    }
    Vec::new()
}

fn handle_sidebar_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let regions = state.layout.get();
    let row_idx =
        regions.sidebar_offset + usize::from(pos.y.saturating_sub(regions.sidebar_list.y));
    match state.sidebar_rows.get(row_idx).cloned() {
        Some(SidebarRow::Header(header)) => {
            set_focus(state, FocusPane::Sidebar);
            let saved = state.toggle_sidebar_section(&header.id);
            return vec![Effect::SaveCollapsedSections(saved)];
        }
        Some(SidebarRow::Channel(entry)) => {
            state.select_channel_by_id(entry.channel.id);
            set_focus(state, FocusPane::Composer);
            return open_selected_channel(state);
        }
        Some(SidebarRow::Thread(summary)) => {
            state.selected_row = row_idx;
            return open_thread_from_summary(state, &summary);
        }
        _ => {}
    }
    set_focus(state, FocusPane::Sidebar);
    Vec::new()
}

fn handle_chat_scroll(state: &mut AppState, pos: Position, scroll_up: bool) -> Vec<Effect> {
    let regions = state.layout.get();
    if contains(regions.messages, pos) {
        let max_scroll = state.last_max_scroll.get();
        if scroll_up {
            state.scroll_from_bottom = state
                .scroll_from_bottom
                .saturating_add(MOUSE_SCROLL_LINES)
                .min(max_scroll);
            return maybe_prefetch_older_posts(state);
        }
        state.scroll_from_bottom = state
            .scroll_from_bottom
            .min(max_scroll)
            .saturating_sub(MOUSE_SCROLL_LINES);
        return maybe_emit_read_receipt(state);
    }
    if contains(regions.thread_stream, pos) {
        if scroll_up {
            state.scroll_thread_up(MOUSE_SCROLL_LINES);
            return maybe_prefetch_older_thread_posts(state);
        }
        state.scroll_thread_down(MOUSE_SCROLL_LINES);
        return Vec::new();
    }
    if contains(regions.sidebar, pos) {
        state.move_sidebar(if scroll_up { -1 } else { 1 });
    }
    Vec::new()
}

fn set_focus(state: &mut AppState, pane: FocusPane) {
    state.focus = pane;
    state.sync_composer_focus();
}

const fn contains(rect: Rect, pos: Position) -> bool {
    rect.width > 0
        && rect.height > 0
        && pos.x >= rect.x
        && pos.x < rect.x.saturating_add(rect.width)
        && pos.y >= rect.y
        && pos.y < rect.y.saturating_add(rect.height)
}
