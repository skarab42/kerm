//! Sidebar keyboard navigation, section folding, mute/notification shortcuts, and channel activation.

use kerm_tui::{ChordEventExt, DispatchOutcome, event::KeyEvent};

use super::{
    Effect,
    category_crud::{
        open_create_category_modal, open_delete_selected_category_modal,
        open_rename_selected_category_modal,
    },
    category_manage::{open_selected_sidebar_move_channel, toggle_selected_sidebar_favorite},
    category_ops::{
        open_mark_selected_category_read, open_sort_selected_category_modal, toggle_unreads_section,
    },
    channel_notify::open_selected_sidebar_channel_notify,
    dm_visibility::close_selected_sidebar_conversation,
    drafts_view::open_drafts_view,
    focus::{focus_contextual_composer, focus_messages_pane},
    mute::{category_collapse_effects, toggle_selected_sidebar_mute},
    search::open_search_modal,
    sidebar_actions::open_sidebar_actions_modal,
    sidebar_move::{enter_sidebar_move_mode, handle_sidebar_move_key},
    threads_view::open_threads_view,
    workspace::open_selected_channel,
};
use crate::{
    keymap::ChatSidebarAction,
    state::{AppState, FocusPane, Overlay},
};

pub(super) fn handle_sidebar_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if state.sidebar_move.is_some() {
        return handle_sidebar_move_key(state, key);
    }
    let DispatchOutcome::Matched(action) = state
        .keymap
        .common
        .chord
        .dispatch_key(&state.keymap.sidebar, key)
    else {
        return Vec::new();
    };
    match action {
        ChatSidebarAction::MoveUp => {
            state.move_sidebar(-1);
            Vec::new()
        }
        ChatSidebarAction::MoveDown => {
            state.move_sidebar(1);
            Vec::new()
        }
        ChatSidebarAction::MoveLeft => handle_sidebar_fold(state, true),
        ChatSidebarAction::MoveRight => handle_sidebar_fold(state, false),
        ChatSidebarAction::JumpTop => {
            state.jump_sidebar_edge(true);
            Vec::new()
        }
        ChatSidebarAction::JumpBottom => {
            state.jump_sidebar_edge(false);
            Vec::new()
        }
        ChatSidebarAction::ToggleSection => {
            if let Some(section_id) = state.selected_show_more_section_id().map(str::to_owned) {
                state.expand_sidebar_section_limit(&section_id);
                Vec::new()
            } else {
                toggle_selected_header(state)
            }
        }
        ChatSidebarAction::Confirm => handle_sidebar_enter(state),
        ChatSidebarAction::SearchLocal => open_search_modal(state, None),
        ChatSidebarAction::FocusComposer => focus_contextual_composer(state),
        ChatSidebarAction::OpenHelp => {
            state.open_overlay(Overlay::Help);
            Vec::new()
        }
        other => dispatch_sidebar_manage_action(state, other),
    }
}

fn dispatch_sidebar_manage_action(state: &mut AppState, action: ChatSidebarAction) -> Vec<Effect> {
    match action {
        ChatSidebarAction::Mute => toggle_selected_sidebar_mute(state),
        ChatSidebarAction::ChannelNotifications => open_selected_sidebar_channel_notify(state),
        ChatSidebarAction::CloseConversation => close_selected_sidebar_conversation(state),
        ChatSidebarAction::Favorite => toggle_selected_sidebar_favorite(state),
        ChatSidebarAction::MoveChannel => open_selected_sidebar_move_channel(state),
        ChatSidebarAction::ReorderCategoryUp => enter_sidebar_move_mode(state, Some(-1)),
        ChatSidebarAction::ReorderCategoryDown => enter_sidebar_move_mode(state, Some(1)),
        ChatSidebarAction::CreateCategory => open_create_category_modal(state),
        ChatSidebarAction::RenameCategory => open_rename_selected_category_modal(state),
        ChatSidebarAction::DeleteCategory => open_delete_selected_category_modal(state),
        ChatSidebarAction::SortCategory => open_sort_selected_category_modal(state),
        ChatSidebarAction::MarkCategoryRead => open_mark_selected_category_read(state),
        ChatSidebarAction::ToggleUnreadsSection => toggle_unreads_section(state, None),
        ChatSidebarAction::OpenActions => open_sidebar_actions_modal(state),
        ChatSidebarAction::MoveUp
        | ChatSidebarAction::MoveDown
        | ChatSidebarAction::MoveLeft
        | ChatSidebarAction::MoveRight
        | ChatSidebarAction::JumpTop
        | ChatSidebarAction::JumpBottom
        | ChatSidebarAction::ToggleSection
        | ChatSidebarAction::Confirm
        | ChatSidebarAction::SearchLocal
        | ChatSidebarAction::FocusComposer
        | ChatSidebarAction::OpenHelp => Vec::new(),
    }
}

fn handle_sidebar_fold(state: &mut AppState, collapse: bool) -> Vec<Effect> {
    if let Some(section_id) = state.selected_section_id().map(str::to_owned) {
        let change = state.set_sidebar_section_collapsed(&section_id, collapse);
        return category_collapse_effects(state, change);
    }
    if collapse {
        state.select_parent_sidebar_header();
        Vec::new()
    } else {
        focus_messages_pane(state)
    }
}

fn toggle_selected_header(state: &mut AppState) -> Vec<Effect> {
    let change = state
        .selected_section_id()
        .map(str::to_owned)
        .and_then(|id| state.toggle_sidebar_section(&id));
    category_collapse_effects(state, change)
}

fn handle_sidebar_enter(state: &mut AppState) -> Vec<Effect> {
    if state.is_threads_view_selected() {
        return open_threads_view(state, None);
    }
    if state.is_drafts_view_selected() {
        return open_drafts_view(state, None);
    }
    if state.selected_section_id().is_some() {
        return toggle_selected_header(state);
    }
    if let Some(section_id) = state.selected_show_more_section_id().map(str::to_owned) {
        state.expand_sidebar_section_limit(&section_id);
        return Vec::new();
    }
    let effects = open_selected_channel(state);
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    effects
}
