//! Centered contextual sidebar Actions modal (`a`).

use kerm_chat_core::sidebar::SidebarMenuAction;
use kerm_tui::Theme;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    move_channel::{SimplePickerModalSpec, render_simple_picker_items, truncated_modal_title},
    sidebar::truncate_to_width,
};
use crate::{
    format::sanitize_terminal_text,
    keymap::{ChatKeymap, ChatSidebarAction},
    state::{AppState, SidebarActionsModalState},
};

const MODAL_WIDTH: u16 = 52;

/// Renders the contextual sidebar Actions modal (`a`) centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &SidebarActionsModalState,
) {
    let title = modal_title(&modal.target_label, area.width);
    let confirm = t!("sidebar_actions.confirm");
    let height = u16::try_from(modal.actions.len().clamp(1, 12).saturating_add(6)).unwrap_or(12);
    let spec = SimplePickerModalSpec {
        width: MODAL_WIDTH,
        height,
        title: &title,
        selected: modal.selected,
        len: modal.actions.len(),
        confirm_label: &confirm,
    };
    render_simple_picker_items(
        frame,
        area,
        state,
        (&spec, &modal.actions),
        |&action, sel, w| action_row_line(action, sel, w, &state.keymap, &state.theme),
    );
}

fn modal_title(target_label: &str, area_width: u16) -> String {
    let safe_target = sanitize_terminal_text(target_label);
    let raw_title = t!("sidebar_actions.title", target = safe_target.as_str());
    truncated_modal_title(&raw_title, MODAL_WIDTH, area_width)
}

fn action_row_line(
    action: SidebarMenuAction,
    selected: bool,
    width: usize,
    keymap: &ChatKeymap,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let key_hint = keymap
        .sidebar
        .primary_key(sidebar_action_for_menu(action))
        .map_or_default(|key| format!("[{key}]"));

    let marker_w = Span::raw(marker).width();
    let hint_w = Span::raw(&key_hint).width();
    let min_gap = usize::from(hint_w > 0);
    let label_budget = width.saturating_sub(marker_w + hint_w + min_gap);
    let label = truncate_to_width(&action_label(action), label_budget);
    let label_w = Span::raw(&label).width();

    let text_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let hint_style = if selected {
        Style::default()
            .fg(theme.accent_secondary)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };

    let mut spans = vec![
        Span::styled(marker, text_style),
        Span::styled(label, text_style),
    ];
    if hint_w > 0 {
        let pad = width.saturating_sub(marker_w + label_w + hint_w).max(1);
        spans.push(Span::raw(" ".repeat(pad)));
        spans.push(Span::styled(key_hint, hint_style));
    }
    Line::from(spans)
}

fn action_label(action: SidebarMenuAction) -> String {
    let key = match action {
        SidebarMenuAction::MoveChannel => "sidebar_actions.move_channel",
        SidebarMenuAction::ToggleFavorite {
            currently_favorited: true,
        } => "sidebar_actions.favorite_remove",
        SidebarMenuAction::ToggleFavorite {
            currently_favorited: false,
        } => "sidebar_actions.favorite_add",
        SidebarMenuAction::ToggleMute {
            currently_muted: true,
        } => "sidebar_actions.unmute",
        SidebarMenuAction::ToggleMute {
            currently_muted: false,
        } => "sidebar_actions.mute",
        SidebarMenuAction::ChannelNotifications => "sidebar_actions.channel_notifications",
        SidebarMenuAction::RenameCategory => "sidebar_actions.rename_category",
        SidebarMenuAction::SortCategory => "sidebar_actions.sort_category",
        SidebarMenuAction::MarkCategoryRead => "sidebar_actions.mark_category_read",
        SidebarMenuAction::ReorderCategoryUp => "sidebar_actions.reorder_category_up",
        SidebarMenuAction::ReorderCategoryDown => "sidebar_actions.reorder_category_down",
        SidebarMenuAction::DeleteCategory => "sidebar_actions.delete_category",
        SidebarMenuAction::CreateCategory => "sidebar_actions.create_category",
        SidebarMenuAction::ToggleUnreadsSection {
            currently_enabled: true,
        } => "sidebar_actions.hide_unreads_section",
        SidebarMenuAction::ToggleUnreadsSection {
            currently_enabled: false,
        } => "sidebar_actions.show_unreads_section",
    };
    t!(key).into_owned()
}

const fn sidebar_action_for_menu(action: SidebarMenuAction) -> ChatSidebarAction {
    match action {
        SidebarMenuAction::MoveChannel => ChatSidebarAction::MoveChannel,
        SidebarMenuAction::ToggleFavorite { .. } => ChatSidebarAction::Favorite,
        SidebarMenuAction::ToggleMute { .. } => ChatSidebarAction::Mute,
        SidebarMenuAction::ChannelNotifications => ChatSidebarAction::ChannelNotifications,
        SidebarMenuAction::RenameCategory => ChatSidebarAction::RenameCategory,
        SidebarMenuAction::SortCategory => ChatSidebarAction::SortCategory,
        SidebarMenuAction::MarkCategoryRead => ChatSidebarAction::MarkCategoryRead,
        SidebarMenuAction::ReorderCategoryUp => ChatSidebarAction::ReorderCategoryUp,
        SidebarMenuAction::ReorderCategoryDown => ChatSidebarAction::ReorderCategoryDown,
        SidebarMenuAction::DeleteCategory => ChatSidebarAction::DeleteCategory,
        SidebarMenuAction::CreateCategory => ChatSidebarAction::CreateCategory,
        SidebarMenuAction::ToggleUnreadsSection { .. } => ChatSidebarAction::ToggleUnreadsSection,
    }
}
