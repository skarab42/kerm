//! Keyboard and paste routing for [`Overlay::ChannelInfo`].

use kerm_chat_core::channel_info::ChannelInfoTab;
use kerm_tui::{
    ChordEventExt, CommonGlobalAction, CommonModalAction, CommonNavAction, DispatchOutcome,
    LayerMatch, ListPickerAction, event::KeyEvent, handle_filterable_picker_key,
};

use super::{
    files::{
        cycle_channel_file_filter, ensure_channel_files_loaded, jump_to_selected_channel_file_post,
        open_selected_channel_file, preview_selected_channel_file, save_selected_channel_file,
    },
    members::{
        SelectedMemberTarget, activate_quick_action, load_next_members_page,
        move_channel_info_selection, selected_member_row_action,
    },
    mutations::{
        handle_add_member_key, handle_confirm_key, open_add_member_mode,
        schedule_add_member_debounce, trigger_remove_or_cancel_selected,
        trigger_toggle_selected_admin,
    },
};
use crate::{
    action::Effect,
    keymap::{ChatChannelInfoAction, ChatGlobalAction, ChatModalAction},
    state::{AppState, Overlay},
};

/// Handles bracketed paste while [`Overlay::ChannelInfo`] is open.
pub(in crate::action) fn paste_channel_info_input(state: &mut AppState, text: &str) -> Vec<Effect> {
    let Overlay::ChannelInfo(modal) = &mut state.overlay else {
        return Vec::new();
    };
    if modal.active_tab != ChannelInfoTab::Members || modal.pending_confirm.is_some() {
        return Vec::new();
    }
    if let Some(add) = &mut modal.add_member {
        let before = add.query.clone();
        kerm_tui::apply_line_paste(&mut add.query, text, true);
        if add.query != before {
            schedule_add_member_debounce(state);
        }
        return Vec::new();
    }
    if modal.filter_focused {
        kerm_tui::apply_line_paste(&mut modal.filter_query, text, true);
        modal.members_selected = 0;
    }
    Vec::new()
}

/// Dispatches keyboard input while [`Overlay::ChannelInfo`] is open.
pub(in crate::action) fn handle_channel_info_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    match common_outcome {
        DispatchOutcome::Pending(_) | DispatchOutcome::Aborted => return Vec::new(),
        DispatchOutcome::Matched(CommonGlobalAction::Dismiss) => {
            dismiss_channel_info_layer(state);
            return Vec::new();
        }
        DispatchOutcome::Unmatched | DispatchOutcome::Matched(_) => {}
    }
    if dispatch_toggle_channel_info(state, key) {
        return Vec::new();
    }

    let (tab, has_confirm, in_add_mode, filter_focused) = match &state.overlay {
        Overlay::ChannelInfo(modal) => (
            modal.active_tab,
            modal.pending_confirm.is_some(),
            modal.add_member.is_some(),
            modal.filter_focused,
        ),
        _ => return Vec::new(),
    };

    if has_confirm {
        return handle_confirm_key(state, key);
    }
    if in_add_mode {
        return handle_add_member_key(state, key);
    }
    if tab == ChannelInfoTab::Members && filter_focused {
        return handle_filter_input_key(state, key);
    }
    match common_outcome {
        DispatchOutcome::Matched(CommonGlobalAction::FocusNext) => {
            return update_channel_info_tab(state, |m| m.cycle_tab(true));
        }
        DispatchOutcome::Matched(CommonGlobalAction::FocusPrev) => {
            return update_channel_info_tab(state, |m| m.cycle_tab(false));
        }
        _ => {}
    }
    dispatch_channel_info_tab_key(state, tab, key)
}

fn dispatch_toggle_channel_info(state: &mut AppState, key: KeyEvent) -> bool {
    match state
        .keymap
        .common
        .chord
        .dispatch_key_layers_with(key, false, |seq| {
            state
                .keymap
                .global
                .probe_filtered(seq, |a| matches!(a, ChatGlobalAction::ToggleChannelInfo))
        }) {
        DispatchOutcome::Matched(_) => {
            state.dismiss_overlay();
            true
        }
        DispatchOutcome::Pending(_) | DispatchOutcome::Aborted => true,
        DispatchOutcome::Unmatched => false,
    }
}

#[derive(Clone, Copy)]
enum ChannelInfoKey {
    CommonModal(CommonModalAction),
    ChatModal(ChatModalAction),
    Local(ChatChannelInfoAction),
    Nav(CommonNavAction),
}

fn probe_channel_info_layers(
    km: &crate::keymap::ChatKeymap,
    tab: ChannelInfoTab,
    seq: &[kerm_tui::KeyInput],
) -> LayerMatch<ChannelInfoKey> {
    use ChatModalAction::{FileJumpToPost, FileOpen};
    use CommonNavAction::{JumpBottom, JumpTop};
    let is_files = tab == ChannelInfoTab::Files;
    km.common
        .modal
        .probe_filtered(seq, |a| match a {
            CommonModalAction::Tab1 | CommonModalAction::Tab2 | CommonModalAction::Tab3 => true,
            CommonModalAction::FilterPrev | CommonModalAction::FilterNext => is_files,
            _ => false,
        })
        .map(ChannelInfoKey::CommonModal)
        .or_else(|| {
            km.modals
                .probe_filtered(seq, |a| is_files && matches!(a, FileOpen | FileJumpToPost))
                .map(ChannelInfoKey::ChatModal)
        })
        .or_else(|| {
            km.channel_info
                .probe_filtered(seq, |a| match a {
                    ChatChannelInfoAction::FileSave => is_files,
                    ChatChannelInfoAction::MembersFilter
                    | ChatChannelInfoAction::MembersAdd
                    | ChatChannelInfoAction::MembersToggleAdmin
                    | ChatChannelInfoAction::MembersRemove => tab == ChannelInfoTab::Members,
                })
                .map(ChannelInfoKey::Local)
        })
        .or_else(|| {
            km.common
                .nav
                .probe_filtered(seq, |a| !matches!(a, JumpTop | JumpBottom))
                .map(ChannelInfoKey::Nav)
        })
}

fn dispatch_channel_info_tab_key(
    state: &mut AppState,
    tab: ChannelInfoTab,
    key: KeyEvent,
) -> Vec<Effect> {
    let mut chord = std::mem::take(&mut state.keymap.common.chord);
    let outcome = chord.dispatch_key_layers(key, |seq| {
        probe_channel_info_layers(&state.keymap, tab, seq)
    });
    state.keymap.common.chord = chord;
    match outcome {
        DispatchOutcome::Matched(ChannelInfoKey::CommonModal(action)) => {
            apply_channel_info_common_modal(state, action)
        }
        DispatchOutcome::Matched(ChannelInfoKey::ChatModal(ChatModalAction::FileOpen)) => {
            open_selected_channel_file(state)
        }
        DispatchOutcome::Matched(ChannelInfoKey::ChatModal(ChatModalAction::FileJumpToPost)) => {
            jump_to_selected_channel_file_post(state)
        }
        DispatchOutcome::Matched(ChannelInfoKey::Local(action)) => {
            apply_channel_info_local_action(state, action)
        }
        DispatchOutcome::Matched(ChannelInfoKey::Nav(nav)) => {
            apply_channel_info_nav(state, tab, nav)
        }
        _ => Vec::new(),
    }
}

fn apply_channel_info_common_modal(state: &mut AppState, action: CommonModalAction) -> Vec<Effect> {
    match action {
        CommonModalAction::Tab1 => {
            update_channel_info_tab(state, |m| m.set_tab(ChannelInfoTab::Info))
        }
        CommonModalAction::Tab2 => {
            update_channel_info_tab(state, |m| m.set_tab(ChannelInfoTab::Members))
        }
        CommonModalAction::Tab3 => {
            update_channel_info_tab(state, |m| m.set_tab(ChannelInfoTab::Files))
        }
        CommonModalAction::FilterPrev => cycle_channel_file_filter(state, false),
        CommonModalAction::FilterNext => cycle_channel_file_filter(state, true),
        _ => Vec::new(),
    }
}

fn apply_channel_info_local_action(
    state: &mut AppState,
    action: ChatChannelInfoAction,
) -> Vec<Effect> {
    match action {
        ChatChannelInfoAction::FileSave => save_selected_channel_file(state),
        ChatChannelInfoAction::MembersFilter => {
            if let Overlay::ChannelInfo(modal) = &mut state.overlay {
                modal.filter_focused = true;
            }
            Vec::new()
        }
        ChatChannelInfoAction::MembersAdd => open_add_member_mode(state),
        ChatChannelInfoAction::MembersToggleAdmin => trigger_toggle_selected_admin(state),
        ChatChannelInfoAction::MembersRemove => trigger_remove_or_cancel_selected(state),
    }
}

fn apply_channel_info_nav(
    state: &mut AppState,
    tab: ChannelInfoTab,
    nav: CommonNavAction,
) -> Vec<Effect> {
    match nav {
        CommonNavAction::Cancel => {
            dismiss_channel_info_layer(state);
            Vec::new()
        }
        CommonNavAction::MoveLeft => update_channel_info_tab(state, |m| m.cycle_tab(false)),
        CommonNavAction::MoveRight => update_channel_info_tab(state, |m| m.cycle_tab(true)),
        CommonNavAction::MoveUp => move_channel_info_selection(state, -1),
        CommonNavAction::MoveDown => move_channel_info_selection(state, 1),
        CommonNavAction::PageUp => move_channel_info_selection(state, -6),
        CommonNavAction::PageDown => move_channel_info_selection(state, 6),
        CommonNavAction::HalfPageUp => move_channel_info_selection(state, -3),
        CommonNavAction::HalfPageDown => move_channel_info_selection(state, 3),
        CommonNavAction::Confirm => match tab {
            ChannelInfoTab::Info => {
                let idx = match &state.overlay {
                    Overlay::ChannelInfo(modal) => modal.info_selected,
                    _ => return Vec::new(),
                };
                activate_quick_action(state, idx)
            }
            ChannelInfoTab::Members => confirm_selected_member_row(state),
            ChannelInfoTab::Files => preview_selected_channel_file(state),
        },
        CommonNavAction::JumpTop | CommonNavAction::JumpBottom => Vec::new(),
    }
}

fn update_channel_info_tab(
    state: &mut AppState,
    update: impl FnOnce(&mut crate::state::ChannelInfoModalState),
) -> Vec<Effect> {
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        update(modal);
    }
    state.keymap.reset_pending();
    ensure_channel_files_loaded(state)
}

fn handle_filter_input_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let Overlay::ChannelInfo(modal) = &mut state.overlay else {
        return Vec::new();
    };
    let action =
        handle_filterable_picker_key(&mut state.keymap.common, &mut modal.filter_query, key);
    match action {
        ListPickerAction::QueryChanged => {
            modal.members_selected = 0;
            Vec::new()
        }
        ListPickerAction::Move(delta) => move_channel_info_selection(state, delta),
        ListPickerAction::Cancel => {
            modal.filter_focused = false;
            if !modal.filter_query.is_empty() {
                modal.filter_query.clear();
                modal.members_selected = 0;
            }
            Vec::new()
        }
        ListPickerAction::Confirm => {
            modal.filter_focused = false;
            Vec::new()
        }
        ListPickerAction::Unhandled => Vec::new(),
    }
}

fn dismiss_channel_info_layer(state: &mut AppState) {
    let should_dismiss = match &mut state.overlay {
        Overlay::ChannelInfo(modal) if modal.pending_confirm.is_some() => {
            modal.pending_confirm = None;
            false
        }
        Overlay::ChannelInfo(modal) if modal.add_member.is_some() => {
            modal.add_member = None;
            false
        }
        Overlay::ChannelInfo(modal)
            if modal.active_tab == ChannelInfoTab::Members && modal.filter_focused =>
        {
            modal.filter_focused = false;
            if !modal.filter_query.is_empty() {
                modal.filter_query.clear();
                modal.members_selected = 0;
            }
            false
        }
        Overlay::ChannelInfo(modal)
            if modal.active_tab == ChannelInfoTab::Members && !modal.filter_query.is_empty() =>
        {
            modal.filter_query.clear();
            modal.members_selected = 0;
            false
        }
        _ => true,
    };
    if should_dismiss {
        state.dismiss_overlay();
    }
}

fn confirm_selected_member_row(state: &mut AppState) -> Vec<Effect> {
    if matches!(
        selected_member_row_action(state),
        Some(SelectedMemberTarget::LoadMore)
    ) {
        return load_next_members_page(state);
    }
    Vec::new()
}
