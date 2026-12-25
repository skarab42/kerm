//! Contextual sidebar Actions modal lifecycle, keyboard navigation, and direct dispatch (`a`).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::models::user::CurrentUser;
use kerm_chat_core::{
    channel_lifecycle::ChannelEditField,
    sidebar::{SidebarMenuAction, available_sidebar_actions, resolve_sidebar_row_context},
};
use kerm_tui::{CommonGlobalAction, DispatchOutcome};
use uuid::Uuid;

use super::{
    Effect,
    browse_channels::open_browse_channels,
    category_crud::{
        open_create_category_modal, open_delete_selected_category_modal,
        open_rename_selected_category_modal,
    },
    category_manage::{
        open_selected_sidebar_move_channel, reorder_selected_sidebar_category,
        toggle_selected_sidebar_favorite,
    },
    category_ops::{
        format_section_display_title, open_mark_selected_category_read,
        open_sort_selected_category_modal, toggle_unreads_section,
    },
    channel_manage::{
        open_archive_confirm_for_id, open_convert_gm_modal_for_id, open_edit_channel_modal_for_id,
        open_privacy_confirm_for_id,
    },
    channel_notify::open_selected_sidebar_channel_notify,
    dm_visibility::close_selected_sidebar_conversation,
    mute::{channel_display_label, toggle_selected_sidebar_mute},
    post_items_picker::dispatch_simple_list_picker,
};
use crate::state::{AppState, Overlay, SidebarActionsModalState, SidebarRow};

/// Opens [`Overlay::SidebarActions`] for the currently highlighted sidebar row (`a`).
///
/// Does nothing when the selected row has no contextual actions (`ThreadsView`, `DraftsView`,
/// `ShowMore`, or no selection).
pub(super) fn open_sidebar_actions_modal(state: &mut AppState) -> Vec<Effect> {
    let Some(row) = state.sidebar_rows.get(state.selected_row) else {
        return Vec::new();
    };
    let Some(ctx) =
        resolve_sidebar_row_context(Some(row), &state.categories, &state.category_order)
    else {
        return Vec::new();
    };
    let is_guest = state.me.as_ref().is_some_and(CurrentUser::is_guest);
    let actions = available_sidebar_actions(&ctx, state.show_unread_section, is_guest);
    if actions.is_empty() {
        return Vec::new();
    }
    let target_label = match row {
        SidebarRow::Channel(entry) => channel_display_label(state, entry.channel.id),
        SidebarRow::Header(header) => {
            format_section_display_title(state, &header.id, &header.title)
        }
        SidebarRow::ThreadsView | SidebarRow::DraftsView | SidebarRow::ShowMore { .. } => {
            return Vec::new();
        }
    };
    state.open_overlay(Overlay::SidebarActions(Box::new(
        SidebarActionsModalState {
            target_label,
            actions,
            selected: 0,
        },
    )));
    Vec::new()
}

/// Handles keyboard input while [`Overlay::SidebarActions`] is open.
pub(super) fn handle_sidebar_actions_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    if key.modifiers == KeyModifiers::NONE {
        match key.code {
            KeyCode::Home => {
                if let Overlay::SidebarActions(modal) = &mut state.overlay {
                    modal.jump_edge(true);
                }
                return Vec::new();
            }
            KeyCode::End => {
                if let Overlay::SidebarActions(modal) = &mut state.overlay {
                    modal.jump_edge(false);
                }
                return Vec::new();
            }
            _ => {}
        }
    }
    dispatch_simple_list_picker(
        state,
        key,
        common_outcome,
        confirm_sidebar_actions_picker,
        move_sidebar_actions_picker,
    )
}

/// Moves the highlighted row in [`Overlay::SidebarActions`] by `delta` with wrap-around.
pub(super) fn move_sidebar_actions_picker(state: &mut AppState, delta: isize) {
    if let Overlay::SidebarActions(modal) = &mut state.overlay {
        modal.move_by(delta);
    }
}

/// Closes [`Overlay::SidebarActions`] and dispatches the chosen action to its existing handler.
pub(super) fn confirm_sidebar_actions_picker(state: &mut AppState) -> Vec<Effect> {
    let Overlay::SidebarActions(modal) = state.take_overlay() else {
        return Vec::new();
    };
    let Some(&action) = modal.actions.get(modal.selected) else {
        return Vec::new();
    };
    dispatch_sidebar_menu_action(state, action)
}

fn selected_sidebar_channel_id(state: &AppState) -> Option<Uuid> {
    match state.sidebar_rows.get(state.selected_row)? {
        SidebarRow::Channel(entry) => Some(entry.channel.id),
        _ => None,
    }
}

fn dispatch_sidebar_menu_action(state: &mut AppState, action: SidebarMenuAction) -> Vec<Effect> {
    match action {
        SidebarMenuAction::MoveChannel => open_selected_sidebar_move_channel(state),
        SidebarMenuAction::ToggleFavorite { .. } => toggle_selected_sidebar_favorite(state),
        SidebarMenuAction::ToggleMute { .. } => toggle_selected_sidebar_mute(state),
        SidebarMenuAction::ChannelNotifications => open_selected_sidebar_channel_notify(state),
        SidebarMenuAction::ChannelInfo => {
            selected_sidebar_channel_id(state).map_or_else(Vec::new, |id| {
                super::channel_info::open_channel_info_modal(
                    state,
                    Some(id),
                    kerm_chat_core::channel_info::ChannelInfoTab::Info,
                )
            })
        }
        SidebarMenuAction::CloseConversation => close_selected_sidebar_conversation(state),
        SidebarMenuAction::ConvertGroupToPrivate => selected_sidebar_channel_id(state)
            .map_or_else(Vec::new, |id| open_convert_gm_modal_for_id(state, id)),
        SidebarMenuAction::BrowseChannels => open_browse_channels(state),
        SidebarMenuAction::CreateChannel => {
            state.open_overlay(Overlay::CreateChannel(Box::default()));
            Vec::new()
        }
        SidebarMenuAction::RenameChannel => selected_sidebar_channel_id(state)
            .map_or_else(Vec::new, |id| {
                open_edit_channel_modal_for_id(state, id, ChannelEditField::DisplayName)
            }),
        SidebarMenuAction::EditChannelHeader => selected_sidebar_channel_id(state)
            .map_or_else(Vec::new, |id| {
                open_edit_channel_modal_for_id(state, id, ChannelEditField::Header)
            }),
        SidebarMenuAction::EditChannelPurpose => selected_sidebar_channel_id(state)
            .map_or_else(Vec::new, |id| {
                open_edit_channel_modal_for_id(state, id, ChannelEditField::Purpose)
            }),
        SidebarMenuAction::ConvertChannelPrivacy { .. } => selected_sidebar_channel_id(state)
            .map_or_else(Vec::new, |id| open_privacy_confirm_for_id(state, id)),
        SidebarMenuAction::ArchiveChannel => selected_sidebar_channel_id(state)
            .map_or_else(Vec::new, |id| open_archive_confirm_for_id(state, id)),
        SidebarMenuAction::RenameCategory => open_rename_selected_category_modal(state),
        SidebarMenuAction::SortCategory => open_sort_selected_category_modal(state),
        SidebarMenuAction::MarkCategoryRead => open_mark_selected_category_read(state),
        SidebarMenuAction::ReorderCategoryUp => reorder_selected_sidebar_category(state, -1),
        SidebarMenuAction::ReorderCategoryDown => reorder_selected_sidebar_category(state, 1),
        SidebarMenuAction::DeleteCategory => open_delete_selected_category_modal(state),
        SidebarMenuAction::CreateCategory => open_create_category_modal(state),
        SidebarMenuAction::ToggleUnreadsSection { .. } => toggle_unreads_section(state, None),
    }
}
