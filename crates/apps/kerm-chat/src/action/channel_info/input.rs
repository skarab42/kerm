//! Keyboard and paste routing for [`Overlay::ChannelInfo`].

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_core::channel_info::ChannelInfoTab;
use kerm_tui::{
    CommonGlobalAction, CommonNavAction, DispatchOutcome, ListPickerAction,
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
        DispatchOutcome::Pending(_) => return Vec::new(),
        DispatchOutcome::Matched(CommonGlobalAction::Dismiss) => {
            dismiss_channel_info_layer(state);
            return Vec::new();
        }
        DispatchOutcome::Unmatched | DispatchOutcome::Matched(_) => {}
    }
    if matches!(
        state.keymap.global.dispatch(key),
        DispatchOutcome::Matched(ChatGlobalAction::ToggleChannelInfo)
    ) {
        state.dismiss_overlay();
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
    if let Some(effects) = handle_tab_switch_key(state, key) {
        return effects;
    }
    match tab {
        ChannelInfoTab::Info => handle_info_tab_key(state, key),
        ChannelInfoTab::Members => handle_members_tab_key(state, key),
        ChannelInfoTab::Files => handle_files_tab_key(state, key),
    }
}

fn handle_tab_switch_key(state: &mut AppState, key: KeyEvent) -> Option<Vec<Effect>> {
    enum TabSwitch {
        Direct(ChannelInfoTab),
        Cycle(bool),
    }
    let switch = match (key.code, key.modifiers) {
        (KeyCode::Tab | KeyCode::Right, KeyModifiers::NONE) => TabSwitch::Cycle(true),
        (KeyCode::BackTab | KeyCode::Left, KeyModifiers::NONE)
        | (KeyCode::BackTab, KeyModifiers::SHIFT) => TabSwitch::Cycle(false),
        (KeyCode::Char('1'), KeyModifiers::ALT) => TabSwitch::Direct(ChannelInfoTab::Info),
        (KeyCode::Char('2'), KeyModifiers::ALT) => TabSwitch::Direct(ChannelInfoTab::Members),
        (KeyCode::Char('3'), KeyModifiers::ALT) => TabSwitch::Direct(ChannelInfoTab::Files),
        _ => return None,
    };
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        match switch {
            TabSwitch::Direct(tab) => modal.set_tab(tab),
            TabSwitch::Cycle(forward) => modal.cycle_tab(forward),
        }
    }
    Some(ensure_channel_files_loaded(state))
}

fn handle_files_tab_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Esc {
        state.dismiss_overlay();
        return Vec::new();
    }
    if key.modifiers == KeyModifiers::ALT {
        match key.code {
            KeyCode::Left => return cycle_channel_file_filter(state, false),
            KeyCode::Right => return cycle_channel_file_filter(state, true),
            _ => {}
        }
    }
    if key.modifiers == KeyModifiers::CONTROL {
        match key.code {
            KeyCode::Char('o' | 'O') => return open_selected_channel_file(state),
            KeyCode::Char('g' | 'G') => return jump_to_selected_channel_file_post(state),
            _ => {}
        }
    }
    if key.modifiers == KeyModifiers::NONE && matches!(key.code, KeyCode::Char('s')) {
        return save_selected_channel_file(state);
    }
    dispatch_tab_nav(state, key, preview_selected_channel_file)
}

fn handle_info_tab_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Esc {
        state.dismiss_overlay();
        return Vec::new();
    }
    dispatch_tab_nav(state, key, |s| {
        let idx = match &s.overlay {
            Overlay::ChannelInfo(modal) => modal.info_selected,
            _ => return Vec::new(),
        };
        activate_quick_action(s, idx)
    })
}

fn handle_members_tab_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Esc {
        let cleared_filter = if let Overlay::ChannelInfo(modal) = &mut state.overlay
            && !modal.filter_query.is_empty()
        {
            modal.filter_query.clear();
            modal.members_selected = 0;
            true
        } else {
            false
        };
        if !cleared_filter {
            state.dismiss_overlay();
        }
        return Vec::new();
    }

    let no_ctrl_alt = !key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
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
    if key.modifiers == KeyModifiers::NONE {
        match key.code {
            KeyCode::Char('a') => return open_add_member_mode(state),
            KeyCode::Char('r') => return trigger_toggle_selected_admin(state),
            KeyCode::Char('d') | KeyCode::Delete => {
                return trigger_remove_or_cancel_selected(state);
            }
            _ => {}
        }
    }

    dispatch_tab_nav(state, key, confirm_selected_member_row)
}

fn dispatch_tab_nav(
    state: &mut AppState,
    key: KeyEvent,
    on_confirm: fn(&mut AppState) -> Vec<Effect>,
) -> Vec<Effect> {
    match state.keymap.common.nav.dispatch(key) {
        DispatchOutcome::Matched(CommonNavAction::Cancel) => {
            state.dismiss_overlay();
            Vec::new()
        }
        DispatchOutcome::Matched(CommonNavAction::MoveUp) => move_channel_info_selection(state, -1),
        DispatchOutcome::Matched(CommonNavAction::MoveDown) => {
            move_channel_info_selection(state, 1)
        }
        DispatchOutcome::Matched(CommonNavAction::PageUp) => move_channel_info_selection(state, -6),
        DispatchOutcome::Matched(CommonNavAction::PageDown) => {
            move_channel_info_selection(state, 6)
        }
        DispatchOutcome::Matched(CommonNavAction::Confirm) => on_confirm(state),
        _ => Vec::new(),
    }
}

fn handle_filter_input_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Esc {
        if let Overlay::ChannelInfo(modal) = &mut state.overlay {
            modal.filter_focused = false;
            if !modal.filter_query.is_empty() {
                modal.filter_query.clear();
                modal.members_selected = 0;
            }
        }
        return Vec::new();
    }
    if key.code == KeyCode::Enter {
        if let Overlay::ChannelInfo(modal) = &mut state.overlay {
            modal.filter_focused = false;
        }
        return Vec::new();
    }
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
            Vec::new()
        }
        ListPickerAction::Confirm | ListPickerAction::Unhandled => Vec::new(),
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
