//! Sidebar category operations: Mark Category as Read, Sort Modes, and Optional `UNREADS` section.

mod sort;

use kerm_chat_core::sidebar::{
    category_matches_section_id, resolve_section_by_query, section_for_channel,
    unread_channel_ids_in_section,
};
use rust_i18n::t;
use uuid::Uuid;

use self::sort::category_display_title;
pub(crate) use self::sort::{category_kind_label, sorting_label};
pub(super) use self::sort::{
    cmd_category_sort, confirm_category_sort_picker, move_category_sort_picker,
    open_sort_selected_category_modal,
};
use super::{
    Effect, PostEffect, WorkspaceAction,
    notify::sync_window_title,
    params::{MarkChannelsReadParams, SetShowUnreadSectionParams},
};
use crate::{
    format::sanitize_terminal_text,
    i18n::format_sidebar_section_title,
    state::{AppState, CategoryMarkReadConfirmState, Overlay, SidebarRow, SidebarSectionTitle},
};

/// Dispatches `ChannelsMarkedRead`, `ChannelsMarkReadFailed`, `ShowUnreadSectionUpdated`, and
/// `ShowUnreadSectionUpdateFailed` workspace actions.
pub(super) fn reduce_category_ops_action(
    state: &mut AppState,
    action: WorkspaceAction,
) -> Vec<Effect> {
    match action {
        WorkspaceAction::ChannelsMarkedRead {
            generation,
            category_title,
            channel_ids,
        } => apply_channels_marked_read(state, generation, &category_title, &channel_ids),
        WorkspaceAction::ChannelsMarkReadFailed {
            generation,
            message,
        } => {
            if generation == state.workspace_generation {
                state.set_error(message);
            }
            Vec::new()
        }
        WorkspaceAction::ShowUnreadSectionUpdated {
            generation,
            enabled,
        } => apply_show_unread_section_updated(state, generation, enabled),
        WorkspaceAction::ShowUnreadSectionUpdateFailed {
            generation,
            previous,
            message,
        } => apply_show_unread_section_update_failed(state, generation, previous, message),
        _ => Vec::new(),
    }
}

/// Opens the mark-category-read confirmation modal for the highlighted sidebar section header (`R`).
pub(super) fn open_mark_selected_category_read(state: &mut AppState) -> Vec<Effect> {
    let Some((section_id, title)) = selected_sidebar_header_meta(state) else {
        return Vec::new();
    };
    open_mark_section_read(state, &section_id, &title)
}

/// Executes `/category read [category]`.
pub(super) fn cmd_category_read(state: &mut AppState, target: Option<&str>) -> Vec<Effect> {
    let Some((section_id, title)) = resolve_read_target(state, target) else {
        if let Some(query) = target {
            let safe = sanitize_terminal_text(query.trim());
            state.set_error(
                t!("category_ops.section_not_found", query = safe.as_str()).into_owned(),
            );
        } else {
            state.set_error(t!("category_ops.read_no_section").into_owned());
        }
        return Vec::new();
    };
    open_mark_section_read(state, &section_id, &title)
}

fn resolve_read_target(state: &AppState, target: Option<&str>) -> Option<(String, String)> {
    if let Some(query) = target {
        let (section_id, title) = resolve_section_by_query(&state.categories, query)?;
        let display = format_section_display_title(state, &section_id, &title);
        return Some((section_id, display));
    }
    if let Some(selected) = selected_sidebar_header_meta(state) {
        return Some(selected);
    }
    let active_id = state.active_channel_id?;
    let section_id = section_for_channel(active_id, &state.sidebar_build_context())?;
    let title = section_display_title_by_id(state, &section_id);
    Some((section_id, title))
}

fn open_mark_section_read(state: &mut AppState, section_id: &str, title: &str) -> Vec<Effect> {
    let channel_ids = unread_channel_ids_in_section(section_id, &state.sidebar_build_context());
    let safe_title = sanitize_terminal_text(title);
    if channel_ids.is_empty() {
        state.set_info(t!("category_ops.no_unreads", category = safe_title.as_str()).into_owned());
        return Vec::new();
    }
    state.open_overlay(Overlay::CategoryMarkReadConfirm(
        CategoryMarkReadConfirmState {
            title: safe_title,
            channel_ids,
        },
    ));
    Vec::new()
}

/// Confirms [`Overlay::CategoryMarkReadConfirm`] and emits [`PostEffect::MarkChannelsRead`].
pub(super) fn confirm_mark_category_read(state: &mut AppState) -> Vec<Effect> {
    let Overlay::CategoryMarkReadConfirm(confirm) = state.take_overlay() else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    vec![Effect::Post(PostEffect::MarkChannelsRead(
        MarkChannelsReadParams {
            generation: state.workspace_generation,
            subdomain: server.name.clone(),
            category_title: confirm.title,
            channel_ids: confirm.channel_ids,
        },
    ))]
}

fn apply_channels_marked_read(
    state: &mut AppState,
    generation: u64,
    category_title: &str,
    channel_ids: &[Uuid],
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    for &ch_id in channel_ids {
        if let Some(ch) = state.channels.iter().find(|c| c.id == ch_id)
            && let Some(member) = state.members.get_mut(&ch_id)
        {
            member.msg_count = ch.total_msg_count;
            member.msg_count_root = ch.total_msg_count_root;
            member.mention_count = 0;
            member.mention_count_root = 0;
            member.urgent_mention_count = 0;
        }
    }
    if state
        .active_channel_id
        .is_some_and(|active| channel_ids.contains(&active))
    {
        state.clear_unread_divider();
    }
    state.rebuild_sidebar();
    let safe_title = sanitize_terminal_text(category_title);
    state.set_info(t!("category_ops.marked_read", category = safe_title.as_str()).into_owned());
    let mut effects =
        super::workspace::start_active_server_refresh(state).map_or_else(Vec::new, |(_, _, fx)| fx);
    if let Some(title_effect) = sync_window_title(state) {
        effects.push(title_effect);
    }
    effects
}

/// Handles `/unreads [on|off]`, reporting a usage error on unrecognized arguments.
pub(super) fn cmd_unreads(
    state: &mut AppState,
    arg: kerm_chat_core::command::UnreadsArg,
) -> Vec<Effect> {
    use kerm_chat_core::command::UnreadsArg;
    match arg {
        UnreadsArg::Toggle => toggle_unreads_section(state, None),
        UnreadsArg::Set(enabled) => toggle_unreads_section(state, Some(enabled)),
        UnreadsArg::Usage => {
            state.set_error(t!("category_ops.unreads_usage").into_owned());
            Vec::new()
        }
    }
}

/// Toggles or explicitly sets the optional top `UNREADS` sidebar section (`u` / `/unreads [on|off]`).
pub(super) fn toggle_unreads_section(state: &mut AppState, target: Option<bool>) -> Vec<Effect> {
    let next = target.unwrap_or(!state.show_unread_section);
    if next == state.show_unread_section {
        let key = if next {
            "category_ops.unreads_already_enabled"
        } else {
            "category_ops.unreads_already_disabled"
        };
        state.set_info(t!(key).into_owned());
        return Vec::new();
    }
    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    let user_id = me.id;
    let previous = state.show_unread_section;
    state.show_unread_section = next;
    state.rebuild_sidebar();
    vec![Effect::Post(PostEffect::SetShowUnreadSection(
        SetShowUnreadSectionParams {
            generation: state.workspace_generation,
            subdomain,
            team_id,
            user_id,
            enabled: next,
            previous,
        },
    ))]
}

fn apply_show_unread_section_updated(
    state: &mut AppState,
    generation: u64,
    enabled: bool,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    state.show_unread_section = enabled;
    state.rebuild_sidebar();
    let key = if enabled {
        "category_ops.unreads_enabled"
    } else {
        "category_ops.unreads_disabled"
    };
    state.set_info(t!(key).into_owned());
    Vec::new()
}

fn apply_show_unread_section_update_failed(
    state: &mut AppState,
    generation: u64,
    previous: bool,
    message: String,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    state.show_unread_section = previous;
    state.rebuild_sidebar();
    state.set_error(message);
    Vec::new()
}

fn selected_sidebar_header_meta(state: &AppState) -> Option<(String, String)> {
    match state.sidebar_rows.get(state.selected_row)? {
        SidebarRow::Header(header) => Some((
            header.id.clone(),
            format_section_display_title(state, &header.id, &header.title),
        )),
        _ => None,
    }
}

fn section_display_title_by_id(state: &AppState, section_id: &str) -> String {
    if let Some(SidebarRow::Header(h)) = state
        .sidebar_rows
        .iter()
        .find(|row| matches!(row, SidebarRow::Header(h) if h.id == section_id))
    {
        return format_section_display_title(state, &h.id, &h.title);
    }
    if let Some(cat) = state
        .categories
        .iter()
        .find(|c| category_matches_section_id(c, section_id))
    {
        return category_display_title(cat);
    }
    match section_id {
        kerm_chat_core::sidebar::SECTION_UNREADS => t!("sidebar.section_unreads").into_owned(),
        kerm_chat_core::sidebar::SECTION_FAVORITES => {
            t!("move_channel.target_favorites").into_owned()
        }
        kerm_chat_core::sidebar::SECTION_CHANNELS => {
            t!("move_channel.target_channels").into_owned()
        }
        kerm_chat_core::sidebar::SECTION_DIRECT_MESSAGES => {
            t!("move_channel.target_dms").into_owned()
        }
        kerm_chat_core::sidebar::SECTION_MUTED => t!("sidebar.muted").into_owned(),
        _ => sanitize_terminal_text(section_id),
    }
}

fn format_section_display_title(
    state: &AppState,
    section_id: &str,
    title: &SidebarSectionTitle,
) -> String {
    if let Some(cat) = state
        .categories
        .iter()
        .find(|c| c.kind == "custom" && category_matches_section_id(c, section_id))
    {
        return sanitize_terminal_text(&cat.display_name);
    }
    match title {
        SidebarSectionTitle::Favorites => t!("move_channel.target_favorites").into_owned(),
        SidebarSectionTitle::Channels => t!("move_channel.target_channels").into_owned(),
        SidebarSectionTitle::DirectMessages => t!("move_channel.target_dms").into_owned(),
        SidebarSectionTitle::Unreads
        | SidebarSectionTitle::Muted
        | SidebarSectionTitle::Custom(_) => {
            sanitize_terminal_text(&format_sidebar_section_title(title))
        }
    }
}
