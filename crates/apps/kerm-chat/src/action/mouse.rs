//! Cross-platform mouse hit-testing for pane focus, channel selection, scrolling, and modals.

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use kerm_chat_api::models::user::PresenceState;
use kerm_tui::{KeymapPreset, hit_list_row};
use ratatui::layout::Position;

use super::{
    Effect, SessionEffect,
    dm::{confirm_dm_picker, move_dm_picker_selection},
    drafts::{close_thread_with_draft_sync, open_draft_entry},
    input::maybe_prefetch_older_posts,
    messages_input::after_scroll_down,
    notify::{activate_notify_settings_item, move_notify_settings},
    overlays::{
        confirm_delete_post, confirm_preset_picker, confirm_status_picker,
        confirm_switcher_selection, confirm_workspace_picker, move_keymap_picker,
        move_status_picker, move_switcher_selection, move_theme_picker, move_workspace_picker,
    },
    reactions::{confirm_reaction_picker, move_reaction_picker},
    search::{jump_to_selected_search_post, move_search_selection},
    thread::maybe_prefetch_older_thread_posts,
    workspace::{open_channel_by_id, open_thread_from_summary},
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
            handle_overlay_list_click(state, pos)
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
        Overlay::KeymapPicker(_) => move_keymap_picker(state, dir),
        Overlay::StatusPicker(_) => move_status_picker(state, dir),
        Overlay::WorkspacePicker(_) => move_workspace_picker(state, dir),
        Overlay::ReactionPicker(_) => move_reaction_picker(state, dir),
        Overlay::Search(_) => move_search_selection(state, dir),
        Overlay::NotifySettings(_) => move_notify_settings(state, dir),
        Overlay::DmPicker(_) => move_dm_picker_selection(state, dir),
        Overlay::MediaPreview(_) => {
            super::media::scroll_media_preview(state, if dir < 0 { -3 } else { 3 });
        }
        Overlay::Help => {
            let max_scroll = state.layout.get().overlay_max_scroll;
            state.help_scroll = kerm_tui::scroll_help_modal(state.help_scroll, max_scroll, dir < 0);
        }
        Overlay::Update(ref mut modal) => {
            let max_scroll = state.layout.get().overlay_max_scroll;
            modal.scroll_by(if dir < 0 { -3 } else { 3 }, max_scroll);
        }
        Overlay::WhatsNew(ref mut modal) => {
            let max_scroll = state.layout.get().overlay_max_scroll;
            modal.scroll_by(if dir < 0 { -3 } else { 3 }, max_scroll);
        }
        Overlay::DeleteConfirm(_) | Overlay::None => {}
    }
}

fn overlay_list_len(state: &AppState) -> Option<usize> {
    match &state.overlay {
        Overlay::QuickSwitcher(sw) => Some(state.filtered_switcher_items(&sw.query).len()),
        Overlay::ThemePicker(_) => Some(state.theme_registry.entries().len()),
        Overlay::KeymapPicker(_) => Some(KeymapPreset::ALL.len()),
        Overlay::StatusPicker(_) => Some(PresenceState::STANDARD.len()),
        Overlay::WorkspacePicker(_) => Some(state.servers.len()),
        Overlay::ReactionPicker(rp) => {
            let active = state.my_reaction_names(rp.post_id);
            Some(filtered_reactions_for_post(&rp.query, &active, &state.custom_emojis).len())
        }
        Overlay::Search(modal) => {
            (!modal.loading).then(|| state.search_modal_visible_posts(modal).len())
        }
        Overlay::NotifySettings(_) => Some(crate::state::NotifySettingsState::ITEM_COUNT),
        Overlay::DmPicker(picker) => Some(state.dm_picker_candidates(picker).len()),
        Overlay::Help
        | Overlay::DeleteConfirm(_)
        | Overlay::MediaPreview(_)
        | Overlay::Update(_)
        | Overlay::WhatsNew(_)
        | Overlay::None => None,
    }
}

fn handle_overlay_list_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let Some(len) = overlay_list_len(state) else {
        return Vec::new();
    };
    let regions = state.layout.get();
    if matches!(state.overlay, Overlay::Search(_)) {
        return handle_search_modal_click(
            state,
            regions.overlay_list,
            regions.overlay_list_offset,
            len,
            pos,
        );
    }
    if matches!(state.overlay, Overlay::NotifySettings(_)) {
        return handle_notify_settings_click(state, regions.overlay_list, pos);
    }
    let Some(idx) = hit_list_row(regions.overlay_list, regions.overlay_list_offset, len, pos)
    else {
        return Vec::new();
    };
    activate_overlay_list_row(state, idx)
}

fn activate_overlay_list_row(state: &mut AppState, idx: usize) -> Vec<Effect> {
    match &mut state.overlay {
        Overlay::QuickSwitcher(sw) => {
            sw.selected = idx;
            confirm_switcher_selection(state)
        }
        Overlay::ThemePicker(picker) => {
            picker.selected = idx;
            confirm_preset_picker(state)
        }
        Overlay::KeymapPicker(picker) => {
            picker.selected = idx;
            confirm_preset_picker(state)
        }
        Overlay::StatusPicker(picker) => {
            picker.selected = idx;
            confirm_status_picker(state)
        }
        Overlay::WorkspacePicker(picker) => {
            picker.selected = idx;
            confirm_workspace_picker(state)
        }
        Overlay::ReactionPicker(rp) => {
            rp.selected = idx;
            confirm_reaction_picker(state)
        }
        Overlay::DmPicker(picker) => {
            picker.selected = idx;
            confirm_dm_picker(state)
        }
        Overlay::Search(_)
        | Overlay::NotifySettings(_)
        | Overlay::Help
        | Overlay::DeleteConfirm(_)
        | Overlay::MediaPreview(_)
        | Overlay::Update(_)
        | Overlay::WhatsNew(_)
        | Overlay::None => Vec::new(),
    }
}

fn handle_search_modal_click(
    state: &mut AppState,
    list_area: ratatui::layout::Rect,
    offset: usize,
    len: usize,
    pos: Position,
) -> Vec<Effect> {
    if !list_area.contains(pos) {
        return Vec::new();
    }
    let idx = offset + usize::from(pos.y.saturating_sub(list_area.y)) / 2;
    if idx >= len {
        return Vec::new();
    }
    if let Overlay::Search(modal) = &mut state.overlay {
        modal.selected = idx;
    }
    jump_to_selected_search_post(state)
}

fn handle_notify_settings_click(
    state: &mut AppState,
    list_area: ratatui::layout::Rect,
    pos: Position,
) -> Vec<Effect> {
    if !list_area.contains(pos) {
        return Vec::new();
    }
    let Some(idx) = kerm_tui::notify_item_at_row(pos.y.saturating_sub(list_area.y)) else {
        return Vec::new();
    };
    if let Overlay::NotifySettings(modal) = &mut state.overlay {
        modal.select(idx);
    }
    activate_notify_settings_item(state, idx)
}

fn handle_chat_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let regions = state.layout.get();
    if regions.thread_close_btn.contains(pos) {
        return close_thread_with_draft_sync(state);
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
                return state
                    .toggle_sidebar_section(&header.id)
                    .map_or_default(|saved| {
                        vec![Effect::Session(SessionEffect::SaveCollapsedSections(saved))]
                    });
            }
            Some(SidebarRow::Channel(entry)) => {
                set_focus(state, FocusPane::Composer);
                return open_channel_by_id(state, entry.channel.id);
            }
            Some(SidebarRow::Draft(entry)) => {
                state.selected_row = row_idx;
                return open_draft_entry(state, &entry);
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
        return after_scroll_down(state);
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
