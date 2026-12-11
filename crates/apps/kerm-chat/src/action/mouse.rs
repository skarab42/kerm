//! Cross-platform mouse hit-testing for pane focus, channel selection, scrolling, and modals.

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use kerm_chat_api::models::user::PresenceState;
use kerm_tui::{ThemePreset, hit_list_row};
use ratatui::layout::Position;

use super::{
    Effect,
    input::maybe_prefetch_older_posts,
    overlays::{
        confirm_delete_post, confirm_status_picker, confirm_switcher_selection,
        confirm_theme_picker, confirm_workspace_picker, move_status_picker,
        move_switcher_selection, move_theme_picker, move_workspace_picker,
    },
    reactions::{confirm_reaction_picker, move_reaction_picker},
    thread::maybe_prefetch_older_thread_posts,
    workspace::{maybe_emit_read_receipt, open_selected_channel, open_thread_from_summary},
};
use crate::state::{AppState, FocusPane, Overlay, Screen, SidebarRow, filtered_reactions_for_post};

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
            if !regions.overlay_modal.contains(pos) || regions.modal_cancel_btn.contains(pos) {
                state.dismiss_overlay();
                return Vec::new();
            }
            if regions.modal_confirm_btn.contains(pos) {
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
            state.help_scroll = kerm_tui::scroll_help_modal(state.help_scroll, max_scroll, dir < 0);
        }
        Overlay::DeleteConfirm(_) | Overlay::None => {}
    }
}

fn handle_reaction_picker_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let regions = state.layout.get();
    let Overlay::ReactionPicker(rp) = &state.overlay else {
        return Vec::new();
    };
    let active = state.my_reaction_names(rp.post_id);
    let len = filtered_reactions_for_post(&rp.query, &active, &state.custom_emojis).len();
    let Some(idx) = hit_list_row(regions.reaction_list, regions.reaction_offset, len, pos) else {
        return Vec::new();
    };
    if let Overlay::ReactionPicker(rp) = &mut state.overlay {
        rp.selected = idx;
        return confirm_reaction_picker(state);
    }
    Vec::new()
}

fn handle_workspace_picker_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let regions = state.layout.get();
    let Some(idx) = hit_list_row(
        regions.workspace_list,
        regions.workspace_offset,
        state.servers.len(),
        pos,
    ) else {
        return Vec::new();
    };
    if let Overlay::WorkspacePicker(picker) = &mut state.overlay {
        picker.selected = idx;
        return confirm_workspace_picker(state);
    }
    Vec::new()
}

fn handle_status_picker_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let regions = state.layout.get();
    let Some(idx) = hit_list_row(regions.status_list, 0, PresenceState::STANDARD.len(), pos) else {
        return Vec::new();
    };
    if let Overlay::StatusPicker(picker) = &mut state.overlay {
        picker.selected = idx;
        return confirm_status_picker(state);
    }
    Vec::new()
}

fn handle_theme_picker_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let regions = state.layout.get();
    let Some(idx) = hit_list_row(regions.theme_list, 0, ThemePreset::ALL.len(), pos) else {
        return Vec::new();
    };
    if let Overlay::ThemePicker(picker) = &mut state.overlay {
        picker.selected = idx;
        return confirm_theme_picker(state);
    }
    Vec::new()
}

fn handle_switcher_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let regions = state.layout.get();
    let Overlay::QuickSwitcher(sw) = &state.overlay else {
        return Vec::new();
    };
    let len = state.filtered_switcher_entries(&sw.query).len();
    let Some(idx) = hit_list_row(regions.switcher_list, regions.switcher_offset, len, pos) else {
        return Vec::new();
    };
    if let Overlay::QuickSwitcher(sw) = &mut state.overlay {
        sw.selected = idx;
        return confirm_switcher_selection(state);
    }
    Vec::new()
}

fn handle_chat_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let regions = state.layout.get();
    if regions.thread_close_btn.contains(pos) {
        state.close_thread();
        return Vec::new();
    }
    if regions.sidebar_list.contains(pos) {
        return handle_sidebar_click(state, pos);
    }
    if regions.sidebar.contains(pos) {
        set_focus(state, FocusPane::Sidebar);
    } else if regions.messages.contains(pos) {
        set_focus(state, FocusPane::Messages);
        if regions.messages_stream.contains(pos) {
            state.select_post_at_screen_row(pos.y);
        }
    } else if regions.composer.contains(pos) {
        set_focus(state, FocusPane::Composer);
    } else if regions.thread_composer.contains(pos) {
        set_focus(state, FocusPane::ThreadComposer);
    } else if regions.thread_area.contains(pos) {
        set_focus(state, FocusPane::ThreadMessages);
        if regions.thread_stream.contains(pos) {
            state.select_thread_post_at_screen_row(pos.y);
        }
    }
    Vec::new()
}

fn handle_sidebar_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let regions = state.layout.get();
    if let Some(row_idx) = hit_list_row(
        regions.sidebar_list,
        regions.sidebar_offset,
        state.sidebar_rows.len(),
        pos,
    ) {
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
            Some(SidebarRow::Spacer) | None => {}
        }
    }
    set_focus(state, FocusPane::Sidebar);
    Vec::new()
}

fn handle_chat_scroll(state: &mut AppState, pos: Position, scroll_up: bool) -> Vec<Effect> {
    let regions = state.layout.get();
    if regions.messages.contains(pos) {
        if scroll_up {
            state.stream.scroll_up(MOUSE_SCROLL_LINES);
            return maybe_prefetch_older_posts(state);
        }
        state.stream.scroll_down(MOUSE_SCROLL_LINES);
        return maybe_emit_read_receipt(state);
    }
    if regions.thread_stream.contains(pos) {
        if scroll_up {
            state.scroll_thread_up(MOUSE_SCROLL_LINES);
            return maybe_prefetch_older_thread_posts(state);
        }
        state.scroll_thread_down(MOUSE_SCROLL_LINES);
        return Vec::new();
    }
    if regions.sidebar.contains(pos) {
        state.move_sidebar(if scroll_up { -1 } else { 1 });
    }
    Vec::new()
}

fn set_focus(state: &mut AppState, pane: FocusPane) {
    state.focus = pane;
    state.sync_composer_focus();
}
