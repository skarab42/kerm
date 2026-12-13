//! Keyboard and selection handlers for the `Ctrl+K` quick-switcher modal.

use crossterm::event::KeyEvent;
use kerm_tui::{ListPickerAction, handle_filterable_picker_key, wrap_index};

use super::{Effect, dm::create_dm_with_user, workspace::open_channel_by_id};
use crate::state::{AppState, FocusPane, Overlay, SwitcherItem};

pub(super) fn handle_switcher_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let Overlay::QuickSwitcher(sw) = &mut state.overlay else {
        return Vec::new();
    };
    match handle_filterable_picker_key(&mut sw.query, key) {
        ListPickerAction::Cancel => {
            state.dismiss_overlay();
            Vec::new()
        }
        ListPickerAction::Confirm => confirm_switcher_selection(state),
        ListPickerAction::Move(delta) => {
            move_switcher_selection(state, delta);
            Vec::new()
        }
        ListPickerAction::QueryChanged => {
            sw.selected = 0;
            Vec::new()
        }
        ListPickerAction::Unhandled => Vec::new(),
    }
}

pub(super) fn move_switcher_selection(state: &mut AppState, delta: isize) {
    let Overlay::QuickSwitcher(sw) = &state.overlay else {
        return;
    };
    let count = state.filtered_switcher_items(&sw.query).len();
    let selected = sw.selected;
    if let (Overlay::QuickSwitcher(sw), Some(idx)) =
        (&mut state.overlay, wrap_index(selected, delta, count))
    {
        sw.selected = idx;
    }
}

enum ChosenSwitcherTarget {
    Channel(uuid::Uuid),
    NewDm(uuid::Uuid),
}

pub(super) fn confirm_switcher_selection(state: &mut AppState) -> Vec<Effect> {
    let Overlay::QuickSwitcher(sw) = state.take_overlay() else {
        return Vec::new();
    };
    let chosen = state
        .filtered_switcher_items(&sw.query)
        .get(sw.selected)
        .map(|item| match item {
            SwitcherItem::Channel(entry) => ChosenSwitcherTarget::Channel(entry.channel.id),
            SwitcherItem::NewDm(user) => ChosenSwitcherTarget::NewDm(user.id),
        });
    let Some(chosen) = chosen else {
        return Vec::new();
    };
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    match chosen {
        ChosenSwitcherTarget::Channel(channel_id) => open_channel_by_id(state, channel_id),
        ChosenSwitcherTarget::NewDm(user_id) => create_dm_with_user(state, user_id, None),
    }
}
