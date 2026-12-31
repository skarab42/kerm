//! Mouse click and wheel handlers for modal overlays (pickers, search, help, update modals).

use kerm_chat_api::{ReminderPreset, models::user::PresenceState};
use kerm_tui::{
    event::{Modifiers, MouseButton, MouseEventKind},
    hit_list_row,
};
use ratatui::layout::{Position, Rect};

use super::overlay_chrome::{
    handle_browse_chrome_click, handle_search_chrome_click, handle_two_line_modal_click,
};
use crate::{
    action::{
        Effect,
        ack::move_ack_details_selection,
        broadcast_confirm::confirm_broadcast_send,
        browse_channels::{dismiss_overlay_with_cancel, move_browse_channels_selection},
        category_crud::{confirm_category_input, confirm_delete_category},
        category_manage::{confirm_move_channel_picker, move_channel_picker},
        category_ops::{
            confirm_category_sort_picker, confirm_mark_category_read, move_category_sort_picker,
        },
        channel_manage::{
            confirm_channel_edit, confirm_channel_lifecycle_modal, confirm_convert_gm,
            confirm_create_channel,
        },
        channel_notify::{click_channel_notify_row, move_channel_notify},
        dm::{click_dm_picker_row, move_dm_picker_selection},
        edit_history::{scroll_edit_history_preview, update_edit_history_if_ready},
        forward_modal::{
            click_forward_modal_target, forward_modal_target_len, move_forward_modal_target,
        },
        info_card::{scroll_info_card, scroll_info_card_x},
        mark_all_read::confirm_mark_all_read,
        media::{scroll_media_preview, scroll_media_preview_x},
        messages_input::HORIZONTAL_SCROLL_STEP,
        move_thread_modal::{
            click_move_thread_modal_target, move_move_thread_modal_target,
            move_thread_modal_target_len,
        },
        notify::{activate_notify_settings_item, move_notify_settings},
        overlays::{
            confirm_delete_post, confirm_preset_picker, confirm_status_picker,
            confirm_switcher_selection, confirm_workspace_picker, move_keymap_picker,
            move_status_picker, move_switcher_selection, move_theme_picker, move_workspace_picker,
        },
        post_items_picker::{confirm_post_items_picker, move_post_items_picker},
        priority::{click_priority_picker_row, move_priority_picker},
        reactions::{confirm_reaction_picker, move_reaction_picker},
        remind_picker::{click_remind_picker_preset, scroll_remind_picker},
        schedule_modal::confirm_schedule_modal,
        search::move_search_selection,
        sidebar_actions::{confirm_sidebar_actions_picker, move_sidebar_actions_picker},
    },
    state::{AppState, Overlay, ScheduleModalFocus, filtered_reactions_for_post},
};

pub(super) fn handle_overlay_mouse(
    state: &mut AppState,
    kind: MouseEventKind,
    modifiers: Modifiers,
    pos: Position,
) -> Vec<Effect> {
    let regions = state.layout.get();
    let shift = modifiers.contains(Modifiers::SHIFT);
    match kind {
        MouseEventKind::Down(MouseButton::Left) => {
            if !regions.overlay_modal.contains(pos) || regions.modal_cancel_btn.contains(pos) {
                return dismiss_overlay_with_cancel(state);
            }
            if regions.modal_confirm_btn.contains(pos) {
                return confirm_overlay_modal_button(state);
            }
            if let Some(effects) = handle_search_chrome_click(state, &regions, pos) {
                return effects;
            }
            if let Some(effects) = handle_browse_chrome_click(state, &regions, pos) {
                return effects;
            }
            if let Some(effects) =
                crate::action::channel_info::handle_channel_info_chrome_click(state, &regions, pos)
            {
                return effects;
            }
            if matches!(state.overlay, Overlay::ChannelInfo(_)) {
                return crate::action::channel_info::handle_channel_info_list_click(
                    state, &regions, pos,
                );
            }
            handle_overlay_list_click(state, pos)
        }
        MouseEventKind::ScrollLeft => {
            scroll_overlay_horizontal(state, -HORIZONTAL_SCROLL_STEP);
            Vec::new()
        }
        MouseEventKind::ScrollRight => {
            scroll_overlay_horizontal(state, HORIZONTAL_SCROLL_STEP);
            Vec::new()
        }
        MouseEventKind::ScrollUp if shift => {
            scroll_overlay_horizontal(state, -HORIZONTAL_SCROLL_STEP);
            Vec::new()
        }
        MouseEventKind::ScrollDown if shift => {
            scroll_overlay_horizontal(state, HORIZONTAL_SCROLL_STEP);
            Vec::new()
        }
        MouseEventKind::ScrollUp => scroll_overlay(state, -1, pos),
        MouseEventKind::ScrollDown => scroll_overlay(state, 1, pos),
        _ => Vec::new(),
    }
}

fn confirm_overlay_modal_button(state: &mut AppState) -> Vec<Effect> {
    match state.overlay {
        Overlay::DeleteConfirm(_) => confirm_delete_post(state),
        Overlay::MarkAllReadConfirm(_) => confirm_mark_all_read(state),
        Overlay::BroadcastConfirm(_) => confirm_broadcast_send(state),
        Overlay::CategoryInput(_) => confirm_category_input(state),
        Overlay::CreateChannel(_) => confirm_create_channel(state),
        Overlay::ChannelEdit(_) => confirm_channel_edit(state),
        Overlay::ConvertGm(_) => confirm_convert_gm(state),
        Overlay::ChannelArchiveConfirm(_) | Overlay::ChannelPrivacyConfirm(_) => {
            confirm_channel_lifecycle_modal(state)
        }
        Overlay::CategoryDeleteConfirm(_) => confirm_delete_category(state),
        Overlay::CategoryMarkReadConfirm(_) => confirm_mark_category_read(state),
        _ => Vec::new(),
    }
}

fn scroll_overlay(state: &mut AppState, dir: isize, pos: Position) -> Vec<Effect> {
    match state.overlay {
        Overlay::QuickSwitcher(_) => move_switcher_selection(state, dir),
        Overlay::BrowseChannels(_) => move_browse_channels_selection(state, dir),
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
        Overlay::ForwardPost(_) => move_forward_modal_target(state, dir),
        Overlay::MoveThread(_) => move_move_thread_modal_target(state, dir),
        Overlay::EditHistory(_) => scroll_edit_history_overlay(state, dir, pos),
        Overlay::RemindersModal(ref mut modal) if !modal.loading => modal.move_selection(dir),
        Overlay::PinnedPosts(ref mut modal) if !modal.loading => modal.move_selection(dir),
        Overlay::AckDetails(_) => move_ack_details_selection(state, dir),
        Overlay::PriorityPicker(_) => move_priority_picker(state, dir),
        Overlay::ChannelInfo(_) => {
            return crate::action::channel_info::scroll_channel_info(state, dir);
        }
        _ => scroll_document_overlay(state, dir),
    }
    Vec::new()
}

fn scroll_edit_history_overlay(state: &mut AppState, dir: isize, pos: Position) {
    let regions = state.layout.get();
    if regions.overlay_preview.contains(pos) {
        let max_scroll = usize::from(regions.overlay_max_scroll);
        scroll_edit_history_preview(state, if dir < 0 { -3 } else { 3 }, max_scroll);
    } else {
        update_edit_history_if_ready(state, |m| m.move_selection(dir));
    }
}

fn scroll_overlay_horizontal(state: &mut AppState, delta: i16) {
    match state.overlay {
        Overlay::MediaPreview(_) => scroll_media_preview_x(state, delta),
        Overlay::InfoCard(_) => scroll_info_card_x(state, delta),
        _ => {}
    }
}

fn scroll_document_overlay(state: &mut AppState, dir: isize) {
    let max_scroll = state.layout.get().overlay_max_scroll;
    match state.overlay {
        Overlay::MediaPreview(_) => scroll_media_preview(state, if dir < 0 { -3 } else { 3 }),
        Overlay::InfoCard(_) => scroll_info_card(state, if dir < 0 { -3 } else { 3 }),
        Overlay::Help => {
            state.help_scroll = kerm_tui::scroll_help_modal(state.help_scroll, max_scroll, dir < 0);
        }
        Overlay::Update(ref mut modal) => {
            modal.scroll_by(if dir < 0 { -3 } else { 3 }, max_scroll);
        }
        Overlay::WhatsNew(ref mut modal) => {
            modal.scroll_by(if dir < 0 { -3 } else { 3 }, max_scroll);
        }
        _ => {}
    }
}

fn overlay_list_len(state: &AppState) -> Option<usize> {
    match &state.overlay {
        Overlay::QuickSwitcher(sw) => Some(
            state
                .filtered_switcher_items(&sw.query, &sw.unjoined_channels)
                .len(),
        ),
        Overlay::BrowseChannels(modal) => (!modal.loading && modal.error.is_none())
            .then(|| state.browse_channels_rows(modal).len()),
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
        Overlay::DmPicker(picker) => Some(state.dm_picker_items(picker).len()),
        Overlay::ScheduleModal(modal) => Some(modal.presets.len()),
        Overlay::RemindPicker(_) => Some(ReminderPreset::ALL.len()),
        Overlay::ForwardPost(_) => Some(forward_modal_target_len(state)),
        Overlay::MoveThread(_) => Some(move_thread_modal_target_len(state)),
        Overlay::EditHistory(modal) => (!modal.is_busy()).then_some(modal.revisions.len()),
        Overlay::RemindersModal(modal) => (!modal.loading).then_some(modal.entries.len()),
        Overlay::PinnedPosts(modal) => (!modal.loading).then_some(modal.posts.len()),
        Overlay::PriorityPicker(_) => Some(crate::state::PriorityPickerState::ROW_COUNT),
        _ => None,
    }
}

fn handle_overlay_list_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let Some(len) = overlay_list_len(state) else {
        return Vec::new();
    };
    let regions = state.layout.get();
    if matches!(
        state.overlay,
        Overlay::Search(_)
            | Overlay::RemindersModal(_)
            | Overlay::PinnedPosts(_)
            | Overlay::BrowseChannels(_)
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
        Overlay::PriorityPicker(_) => {
            click_priority_picker_row(state, idx);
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
        Overlay::DmPicker(_) => click_dm_picker_row(state, idx),
        Overlay::ScheduleModal(modal) => {
            modal.focus = ScheduleModalFocus::Presets;
            modal.selected_preset = idx;
            confirm_schedule_modal(state)
        }
        Overlay::RemindPicker(_) => click_remind_picker_preset(state, idx),
        Overlay::ForwardPost(_) => {
            click_forward_modal_target(state, idx);
            Vec::new()
        }
        Overlay::MoveThread(_) => click_move_thread_modal_target(state, idx),
        Overlay::EditHistory(_) => {
            update_edit_history_if_ready(state, |m| m.select_index(idx));
            Vec::new()
        }
        _ => Vec::new(),
    }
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
