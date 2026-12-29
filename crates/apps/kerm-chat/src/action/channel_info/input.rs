//! Keyboard and paste routing for [`Overlay::ChannelInfo`].

use kerm_chat_core::channel_info::ChannelInfoTab;
use kerm_tui::{
    CommonGlobalAction, CommonNavAction, DispatchOutcome, ListPickerAction,
    event::{KeyCode, KeyEvent, Modifiers},
    handle_filterable_picker_key,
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
    keymap::ChatGlobalAction,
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
    if let Some(effects) = handle_tab_switch_key(state, key, common_outcome) {
        return effects;
    }
    match tab {
        ChannelInfoTab::Info => handle_info_tab_key(state, key),
        ChannelInfoTab::Members => handle_members_tab_key(state, key),
        ChannelInfoTab::Files => handle_files_tab_key(state, key),
    }
}

fn dispatch_toggle_channel_info(state: &mut AppState, key: KeyEvent) -> bool {
    match state
        .keymap
        .common
        .chord
        .dispatch_layers_with(key, false, |seq| {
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

fn handle_tab_switch_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Option<Vec<Effect>> {
    enum TabSwitch {
        Direct(ChannelInfoTab),
        Cycle(bool),
    }
    let switch = match common_outcome {
        DispatchOutcome::Matched(CommonGlobalAction::FocusNext) => TabSwitch::Cycle(true),
        DispatchOutcome::Matched(CommonGlobalAction::FocusPrev) => TabSwitch::Cycle(false),
        _ if !state.keymap.common.chord.is_pending() => match (key.code, key.modifiers) {
            (KeyCode::Char('1'), Modifiers::ALT) => TabSwitch::Direct(ChannelInfoTab::Info),
            (KeyCode::Char('2'), Modifiers::ALT) => TabSwitch::Direct(ChannelInfoTab::Members),
            (KeyCode::Char('3'), Modifiers::ALT) => TabSwitch::Direct(ChannelInfoTab::Files),
            _ => return None,
        },
        _ => return None,
    };
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        match switch {
            TabSwitch::Direct(tab) => modal.set_tab(tab),
            TabSwitch::Cycle(forward) => modal.cycle_tab(forward),
        }
    }
    state.keymap.reset_pending();
    Some(ensure_channel_files_loaded(state))
}

fn handle_files_tab_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if let Some(effects) = dispatch_tab_nav(state, key, preview_selected_channel_file) {
        return effects;
    }
    if key.modifiers == Modifiers::ALT {
        match key.code {
            KeyCode::Left => return cycle_channel_file_filter(state, false),
            KeyCode::Right => return cycle_channel_file_filter(state, true),
            _ => {}
        }
    }
    if key.modifiers == Modifiers::CONTROL {
        match key.code {
            KeyCode::Char('o' | 'O') => return open_selected_channel_file(state),
            KeyCode::Char('g' | 'G') => return jump_to_selected_channel_file_post(state),
            _ => {}
        }
    }
    if key.modifiers == Modifiers::NONE && matches!(key.code, KeyCode::Char('s')) {
        return save_selected_channel_file(state);
    }
    Vec::new()
}

fn handle_info_tab_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    dispatch_tab_nav(state, key, |s| {
        let idx = match &s.overlay {
            Overlay::ChannelInfo(modal) => modal.info_selected,
            _ => return Vec::new(),
        };
        activate_quick_action(s, idx)
    })
    .unwrap_or_default()
}

fn handle_members_tab_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if let Some(effects) = dispatch_tab_nav(state, key, confirm_selected_member_row) {
        return effects;
    }
    let no_ctrl_alt = !key
        .modifiers
        .intersects(Modifiers::CONTROL | Modifiers::ALT);
    if no_ctrl_alt {
        match key.code {
            KeyCode::Char('/') => {
                if let Overlay::ChannelInfo(modal) = &mut state.overlay {
                    modal.filter_focused = true;
                }
                return Vec::new();
            }
            KeyCode::Char('+') => return open_add_member_mode(state),
            _ => {}
        }
    }
    if key.modifiers == Modifiers::NONE {
        match key.code {
            KeyCode::Char('a') => return open_add_member_mode(state),
            KeyCode::Char('r') => return trigger_toggle_selected_admin(state),
            KeyCode::Char('d') | KeyCode::Delete => {
                return trigger_remove_or_cancel_selected(state);
            }
            _ => {}
        }
    }
    Vec::new()
}

fn dispatch_tab_nav(
    state: &mut AppState,
    key: KeyEvent,
    on_confirm: fn(&mut AppState) -> Vec<Effect>,
) -> Option<Vec<Effect>> {
    match state
        .keymap
        .common
        .chord
        .dispatch_one(&state.keymap.common.nav, key)
    {
        DispatchOutcome::Matched(CommonNavAction::Cancel) => {
            dismiss_channel_info_layer(state);
            Some(Vec::new())
        }
        DispatchOutcome::Matched(CommonNavAction::MoveLeft) => {
            Some(cycle_channel_info_tab(state, false))
        }
        DispatchOutcome::Matched(CommonNavAction::MoveRight) => {
            Some(cycle_channel_info_tab(state, true))
        }
        DispatchOutcome::Matched(CommonNavAction::MoveUp) => {
            Some(move_channel_info_selection(state, -1))
        }
        DispatchOutcome::Matched(CommonNavAction::MoveDown) => {
            Some(move_channel_info_selection(state, 1))
        }
        DispatchOutcome::Matched(CommonNavAction::PageUp) => {
            Some(move_channel_info_selection(state, -6))
        }
        DispatchOutcome::Matched(CommonNavAction::PageDown) => {
            Some(move_channel_info_selection(state, 6))
        }
        DispatchOutcome::Matched(CommonNavAction::HalfPageUp) => {
            Some(move_channel_info_selection(state, -3))
        }
        DispatchOutcome::Matched(CommonNavAction::HalfPageDown) => {
            Some(move_channel_info_selection(state, 3))
        }
        DispatchOutcome::Matched(CommonNavAction::Confirm) => Some(on_confirm(state)),
        DispatchOutcome::Pending(_) | DispatchOutcome::Aborted => Some(Vec::new()),
        DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => None,
    }
}

fn cycle_channel_info_tab(state: &mut AppState, forward: bool) -> Vec<Effect> {
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.cycle_tab(forward);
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
