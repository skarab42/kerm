//! Mouse click and wheel handlers for modal overlays (pickers, search, help, update modals).

use crossterm::event::{KeyModifiers, MouseButton, MouseEventKind};
use kerm_chat_api::{ReminderPreset, models::user::PresenceState};
use kerm_chat_core::search::FileTypeFilter;
use kerm_tui::hit_list_row;
use ratatui::layout::{Position, Rect};

use crate::{
    action::{
        Effect,
        broadcast_confirm::confirm_broadcast_send,
        category_crud::{confirm_category_input, confirm_delete_category},
        category_manage::{confirm_move_channel_picker, move_channel_picker},
        category_ops::{
            confirm_category_sort_picker, confirm_mark_category_read, move_category_sort_picker,
        },
        channel_notify::{click_channel_notify_row, move_channel_notify},
        dm::{confirm_dm_picker, move_dm_picker_selection},
        mark_all_read::confirm_mark_all_read,
        media::{scroll_media_preview, scroll_media_preview_x},
        messages_input::HORIZONTAL_SCROLL_STEP,
        notify::{activate_notify_settings_item, move_notify_settings},
        overlays::{
            confirm_delete_post, confirm_preset_picker, confirm_status_picker,
            confirm_switcher_selection, confirm_workspace_picker, move_keymap_picker,
            move_status_picker, move_switcher_selection, move_theme_picker, move_workspace_picker,
        },
        pinned_modal::jump_to_selected_pinned_post,
        post_items_picker::{confirm_post_items_picker, move_post_items_picker},
        reactions::{confirm_reaction_picker, move_reaction_picker},
        remind_picker::{click_remind_picker_preset, scroll_remind_picker},
        reminders_modal::open_selected_reminder,
        schedule_modal::confirm_schedule_modal,
        search::{
            jump_to_selected_search_post, move_search_selection, preview_selected_search_file,
            set_file_type_filter, switch_search_tab_to,
        },
        sidebar_actions::{confirm_sidebar_actions_picker, move_sidebar_actions_picker},
    },
    state::{AppState, Overlay, ScheduleModalFocus, SearchTab, filtered_reactions_for_post},
};

pub(super) fn handle_overlay_mouse(
    state: &mut AppState,
    kind: MouseEventKind,
    modifiers: KeyModifiers,
    pos: Position,
) -> Vec<Effect> {
    let regions = state.layout.get();
    let shift = modifiers.contains(KeyModifiers::SHIFT);
    match kind {
        MouseEventKind::Down(MouseButton::Left) => {
            if !regions.overlay_modal.contains(pos) || regions.modal_cancel_btn.contains(pos) {
                state.dismiss_overlay();
                return Vec::new();
            }
            if regions.modal_confirm_btn.contains(pos) {
                return match state.overlay {
                    Overlay::DeleteConfirm(_) => confirm_delete_post(state),
                    Overlay::MarkAllReadConfirm(_) => confirm_mark_all_read(state),
                    Overlay::BroadcastConfirm(_) => confirm_broadcast_send(state),
                    Overlay::CategoryInput(_) => confirm_category_input(state),
                    Overlay::CategoryDeleteConfirm(_) => confirm_delete_category(state),
                    Overlay::CategoryMarkReadConfirm(_) => confirm_mark_category_read(state),
                    _ => Vec::new(),
                };
            }
            if let Some(effects) = handle_search_chrome_click(state, &regions, pos) {
                return effects;
            }
            handle_overlay_list_click(state, pos)
        }
        MouseEventKind::ScrollLeft => {
            scroll_media_preview_x(state, -HORIZONTAL_SCROLL_STEP);
            Vec::new()
        }
        MouseEventKind::ScrollRight => {
            scroll_media_preview_x(state, HORIZONTAL_SCROLL_STEP);
            Vec::new()
        }
        MouseEventKind::ScrollUp if shift => {
            scroll_media_preview_x(state, -HORIZONTAL_SCROLL_STEP);
            Vec::new()
        }
        MouseEventKind::ScrollDown if shift => {
            scroll_media_preview_x(state, HORIZONTAL_SCROLL_STEP);
            Vec::new()
        }
        MouseEventKind::ScrollUp => scroll_overlay(state, -1),
        MouseEventKind::ScrollDown => scroll_overlay(state, 1),
        _ => Vec::new(),
    }
}

fn scroll_overlay(state: &mut AppState, dir: isize) -> Vec<Effect> {
    match state.overlay {
        Overlay::QuickSwitcher(_) => move_switcher_selection(state, dir),
        Overlay::ThemePicker(_) => move_theme_picker(state, dir),
        Overlay::KeymapPicker(_) => move_keymap_picker(state, dir),
        Overlay::StatusPicker(_) => move_status_picker(state, dir),
        Overlay::WorkspacePicker(_) => move_workspace_picker(state, dir),
        Overlay::PostItemsPicker(_) => move_post_items_picker(state, dir),
        Overlay::ReactionPicker(_) => move_reaction_picker(state, dir),
        Overlay::Search(_) => return move_search_selection(state, dir),
        Overlay::NotifySettings(_) => move_notify_settings(state, dir),
        Overlay::ChannelNotify(_) => move_channel_notify(state, dir),
        Overlay::MoveChannel(_) => move_channel_picker(state, dir),
        Overlay::SidebarActions(_) => move_sidebar_actions_picker(state, dir),
        Overlay::CategorySort(_) => move_category_sort_picker(state, dir),
        Overlay::DmPicker(_) => move_dm_picker_selection(state, dir),
        Overlay::ScheduleModal(ref mut modal) => {
            modal.focus = ScheduleModalFocus::Presets;
            modal.move_preset(dir);
        }
        Overlay::RemindPicker(_) => scroll_remind_picker(state, dir),
        Overlay::RemindersModal(ref mut modal) if !modal.loading => modal.move_selection(dir),
        Overlay::PinnedPosts(ref mut modal) if !modal.loading => modal.move_selection(dir),
        Overlay::MediaPreview(_) => scroll_media_preview(state, if dir < 0 { -3 } else { 3 }),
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
        Overlay::RemindersModal(_)
        | Overlay::PinnedPosts(_)
        | Overlay::DeleteConfirm(_)
        | Overlay::MarkAllReadConfirm(_)
        | Overlay::BroadcastConfirm(_)
        | Overlay::CategoryInput(_)
        | Overlay::CategoryDeleteConfirm(_)
        | Overlay::CategoryMarkReadConfirm(_)
        | Overlay::None => {}
    }
    Vec::new()
}

fn overlay_list_len(state: &AppState) -> Option<usize> {
    match &state.overlay {
        Overlay::QuickSwitcher(sw) => Some(state.filtered_switcher_items(&sw.query).len()),
        Overlay::ThemePicker(_) => Some(state.theme_registry.entries().len()),
        Overlay::KeymapPicker(_) => Some(state.keymap_registry.entries().len()),
        Overlay::StatusPicker(_) => Some(PresenceState::STANDARD.len()),
        Overlay::WorkspacePicker(_) => Some(state.servers.len()),
        Overlay::PostItemsPicker(picker) => Some(picker.items.len()),
        Overlay::ReactionPicker(rp) => {
            let active = state.my_reaction_names(rp.post_id);
            Some(filtered_reactions_for_post(&rp.query, &active, &state.custom_emojis).len())
        }
        Overlay::Search(modal) => (!modal.loading).then(|| state.search_modal_visible_len(modal)),
        Overlay::NotifySettings(_) => Some(crate::state::NotifySettingsState::ITEM_COUNT),
        Overlay::ChannelNotify(_) => Some(crate::state::ChannelNotifyState::ROW_COUNT),
        Overlay::MoveChannel(modal) => Some(modal.targets.len()),
        Overlay::SidebarActions(modal) => Some(modal.actions.len()),
        Overlay::CategorySort(_) => Some(crate::state::CategorySortModalState::OPTIONS.len()),
        Overlay::DmPicker(picker) => Some(state.dm_picker_candidates(picker).len()),
        Overlay::ScheduleModal(modal) => Some(modal.presets.len()),
        Overlay::RemindPicker(_) => Some(ReminderPreset::ALL.len()),
        Overlay::RemindersModal(modal) => (!modal.loading).then_some(modal.entries.len()),
        Overlay::PinnedPosts(modal) => (!modal.loading).then_some(modal.posts.len()),
        Overlay::Help
        | Overlay::DeleteConfirm(_)
        | Overlay::MarkAllReadConfirm(_)
        | Overlay::BroadcastConfirm(_)
        | Overlay::CategoryInput(_)
        | Overlay::CategoryDeleteConfirm(_)
        | Overlay::CategoryMarkReadConfirm(_)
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
    if matches!(
        state.overlay,
        Overlay::Search(_) | Overlay::RemindersModal(_) | Overlay::PinnedPosts(_)
    ) {
        return handle_two_line_modal_click(state, &regions, len, pos);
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
        Overlay::PostItemsPicker(picker) => {
            picker.selected = idx;
            confirm_post_items_picker(state)
        }
        Overlay::ReactionPicker(rp) => {
            rp.selected = idx;
            confirm_reaction_picker(state)
        }
        _ => activate_secondary_overlay_row(state, idx),
    }
}

fn activate_secondary_overlay_row(state: &mut AppState, idx: usize) -> Vec<Effect> {
    match &mut state.overlay {
        Overlay::ChannelNotify(_) => {
            click_channel_notify_row(state, idx);
            Vec::new()
        }
        Overlay::MoveChannel(modal) => {
            modal.selected = idx;
            confirm_move_channel_picker(state)
        }
        Overlay::SidebarActions(modal) => {
            modal.selected = idx;
            confirm_sidebar_actions_picker(state)
        }
        Overlay::CategorySort(modal) => {
            modal.selected = idx;
            confirm_category_sort_picker(state)
        }
        Overlay::DmPicker(picker) => {
            picker.selected = idx;
            confirm_dm_picker(state)
        }
        Overlay::ScheduleModal(modal) => {
            modal.focus = ScheduleModalFocus::Presets;
            modal.selected_preset = idx;
            confirm_schedule_modal(state)
        }
        Overlay::RemindPicker(_) => click_remind_picker_preset(state, idx),
        _ => Vec::new(),
    }
}

fn handle_two_line_modal_click(
    state: &mut AppState,
    regions: &crate::state::LayoutRegions,
    len: usize,
    pos: Position,
) -> Vec<Effect> {
    let list_area = regions.overlay_list;
    if !list_area.contains(pos) {
        return Vec::new();
    }
    let idx = regions.overlay_list_offset + usize::from(pos.y.saturating_sub(list_area.y)) / 2;
    if idx >= len {
        return Vec::new();
    }
    match &mut state.overlay {
        Overlay::Search(modal) => {
            let tab = modal.tab;
            modal.selected = idx;
            if tab == SearchTab::Files {
                preview_selected_search_file(state)
            } else {
                jump_to_selected_search_post(state)
            }
        }
        Overlay::RemindersModal(modal) => {
            modal.selected = idx;
            open_selected_reminder(state)
        }
        Overlay::PinnedPosts(modal) => {
            modal.selected = idx;
            jump_to_selected_pinned_post(state)
        }
        _ => Vec::new(),
    }
}

fn handle_search_chrome_click(
    state: &mut AppState,
    regions: &crate::state::LayoutRegions,
    pos: Position,
) -> Option<Vec<Effect>> {
    let Overlay::Search(modal) = &state.overlay else {
        return None;
    };
    for (idx, rect) in regions.search_tabs.iter().enumerate() {
        if rect.contains(pos)
            && let Some(tab) = SearchTab::from_index(idx)
        {
            return Some(switch_search_tab_to(state, tab));
        }
    }
    if modal.tab == SearchTab::Files {
        for (idx, rect) in regions.search_file_chips.iter().enumerate() {
            if rect.contains(pos)
                && let Some(&filter) = FileTypeFilter::ALL.get(idx)
            {
                return Some(set_file_type_filter(state, filter));
            }
        }
    }
    None
}

fn handle_notify_settings_click(
    state: &mut AppState,
    list_area: Rect,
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
