//! Interactive sidebar Move/Reorder mode actions backed by [`SidebarMoveSession`].

use kerm_chat_core::sidebar::{
    SidebarMoveCommit, SidebarMoveSession, SidebarMoveTarget, SidebarMoveVisibility,
    category_matches_section_id, parent_section_id_for_row, visible_sidebar_category_ids,
    visible_sidebar_channel_ids,
};
use kerm_tui::{ChordEventExt, CommonNavAction, DispatchOutcome, event::KeyEvent};

use super::{
    Effect, PostEffect,
    params::{CategoriesUpdateOrigin, CategoriesUpdateParams, CategoryOrderUpdateParams},
    workspace::start_active_server_refresh,
};
use crate::{
    keymap::ChatSidebarAction,
    state::{AppState, FocusPane, SidebarRow},
};

/// Enters interactive sidebar Move/Reorder mode for the currently highlighted category or channel,
/// optionally taking an immediate preview step (`initial_step`) with zero network calls.
pub(super) fn enter_sidebar_move_mode(
    state: &mut AppState,
    initial_step: Option<isize>,
) -> Vec<Effect> {
    let visible_channels = visible_sidebar_channel_ids(&state.sidebar_rows);
    let visible_categories = visible_sidebar_category_ids(&state.sidebar_rows, &state.categories);
    let visibility = SidebarMoveVisibility {
        channels: &visible_channels,
        categories: Some(&visible_categories),
    };
    let Some(session) = start_session_for_selected_row(state, visibility) else {
        return Vec::new();
    };
    state.focus = FocusPane::Sidebar;
    state.sync_composer_focus();
    if let Some(delta) = initial_step {
        session.step(
            delta,
            &mut state.categories,
            &mut state.category_order,
            visibility,
        );
    }
    state.sidebar_move = Some(session);
    state.rebuild_sidebar();
    anchor_selected_row_to_move_target(state);
    Vec::new()
}

fn start_session_for_selected_row(
    state: &AppState,
    visibility: SidebarMoveVisibility<'_>,
) -> Option<SidebarMoveSession> {
    match state.sidebar_rows.get(state.selected_row)? {
        SidebarRow::Header(header) => {
            let cat_id = state
                .categories
                .iter()
                .find(|cat| category_matches_section_id(cat, &header.id))?
                .id
                .as_str();
            SidebarMoveSession::start_category(
                cat_id,
                &state.categories,
                &state.category_order,
                visibility.categories,
            )
        }
        SidebarRow::Channel(entry) => {
            let section_id = parent_section_id_for_row(&state.sidebar_rows, state.selected_row)
                .unwrap_or_default();
            SidebarMoveSession::start_channel(
                entry.channel.id,
                entry.channel.kind,
                section_id,
                &state.categories,
                visibility.channels,
            )
        }
        _ => None,
    }
}

/// Handles keyboard input while interactive sidebar Move/Reorder mode is active.
///
/// Steps on navigation/reorder keys, commits on confirm, cancels on `Cancel`, and swallows all
/// other non-global sidebar keys to prevent accidental mute/delete/open actions mid-move.
pub(super) fn handle_sidebar_move_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match state.keymap.common.chord.dispatch_key_pair_probe(
        &state.keymap.common.nav,
        &state.keymap.sidebar,
        key,
        |m, seq| m.probe_filtered(seq, |a| matches!(a, CommonNavAction::Cancel)),
    ) {
        DispatchOutcome::Matched(kerm_tui::TwoLayerAction::First(CommonNavAction::Cancel)) => {
            cancel_sidebar_move(state)
        }
        DispatchOutcome::Matched(kerm_tui::TwoLayerAction::Second(
            ChatSidebarAction::MoveUp | ChatSidebarAction::ReorderCategoryUp,
        )) => step_sidebar_move(state, -1),
        DispatchOutcome::Matched(kerm_tui::TwoLayerAction::Second(
            ChatSidebarAction::MoveDown | ChatSidebarAction::ReorderCategoryDown,
        )) => step_sidebar_move(state, 1),
        DispatchOutcome::Matched(kerm_tui::TwoLayerAction::Second(ChatSidebarAction::Confirm)) => {
            commit_sidebar_move(state)
        }
        _ => Vec::new(),
    }
}

/// Marks a deferred channel refresh and returns `true` when interactive sidebar Move/Reorder
/// mode is active, preventing in-flight server responses from clobbering the local preview.
pub(super) const fn defer_if_sidebar_moving(state: &mut AppState) -> bool {
    if state.sidebar_move.is_some() {
        state.deferred_channels_refresh = true;
        true
    } else {
        false
    }
}

/// Cancels any active sidebar Move/Reorder session and clears `deferred_channels_refresh`
/// before applying an authoritative failure rollback.
pub(super) fn abort_sidebar_move_for_rollback(state: &mut AppState) -> bool {
    if let Some(session) = state.sidebar_move.take() {
        session.cancel(&mut state.categories, &mut state.category_order);
        state.deferred_channels_refresh = false;
        true
    } else {
        false
    }
}

/// Cancels any active sidebar Move/Reorder session, restoring the pre-move snapshot.
///
/// Emits zero network calls unless a background channel refresh was deferred while moving,
/// in which case a single coalesced `RefreshChannels` query is emitted.
pub(super) fn cancel_sidebar_move(state: &mut AppState) -> Vec<Effect> {
    let Some(session) = state.sidebar_move.take() else {
        return Vec::new();
    };
    session.cancel(&mut state.categories, &mut state.category_order);
    state.rebuild_sidebar();
    flush_deferred_channels_refresh(state)
}

fn step_sidebar_move(state: &mut AppState, delta: isize) -> Vec<Effect> {
    let Some(session) = state.sidebar_move.as_ref() else {
        return Vec::new();
    };
    let visible_channels = visible_sidebar_channel_ids(&state.sidebar_rows);
    let visible_categories = visible_sidebar_category_ids(&state.sidebar_rows, &state.categories);
    let visibility = SidebarMoveVisibility {
        channels: &visible_channels,
        categories: Some(&visible_categories),
    };
    let moved = session.step(
        delta,
        &mut state.categories,
        &mut state.category_order,
        visibility,
    );
    if moved {
        state.rebuild_sidebar();
        anchor_selected_row_to_move_target(state);
    }
    Vec::new()
}

fn commit_sidebar_move(state: &mut AppState) -> Vec<Effect> {
    let Some(session) = state.sidebar_move.take() else {
        return Vec::new();
    };
    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        session.cancel(&mut state.categories, &mut state.category_order);
        state.deferred_channels_refresh = false;
        state.rebuild_sidebar();
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    let user_id = me.id;
    let commit = session.commit(&state.categories, &state.category_order, user_id, team_id);
    state.rebuild_sidebar();

    match commit {
        None => flush_deferred_channels_refresh(state),
        Some(SidebarMoveCommit::CategoryOrder {
            order,
            rollback_order,
        }) => {
            state.deferred_channels_refresh = false;
            vec![Effect::Post(PostEffect::UpdateCategoryOrder(
                CategoryOrderUpdateParams {
                    generation: state.workspace_generation,
                    subdomain,
                    team_id,
                    order,
                    rollback_order,
                },
            ))]
        }
        Some(SidebarMoveCommit::Categories {
            requests,
            rollback_categories,
        }) => {
            state.deferred_channels_refresh = false;
            let mut effects = vec![Effect::Post(PostEffect::UpdateCategories(
                CategoriesUpdateParams {
                    generation: state.workspace_generation,
                    subdomain,
                    team_id,
                    categories: requests,
                    rollback_categories,
                    origin: CategoriesUpdateOrigin::SidebarMove,
                },
            ))];
            effects.extend(super::notify::sync_window_title(state));
            effects
        }
    }
}

fn flush_deferred_channels_refresh(state: &mut AppState) -> Vec<Effect> {
    if !std::mem::take(&mut state.deferred_channels_refresh) {
        return Vec::new();
    }
    start_active_server_refresh(state).map_or_else(Vec::new, |(_, _, effects)| effects)
}

fn anchor_selected_row_to_move_target(state: &mut AppState) {
    let Some(target) = state
        .sidebar_move
        .as_ref()
        .map(SidebarMoveSession::target)
        .cloned()
    else {
        return;
    };
    match target {
        SidebarMoveTarget::Category { category_id } => {
            if let Some(pos) = state.sidebar_rows.iter().position(|row| {
                matches!(
                    row,
                    SidebarRow::Header(header)
                        if state
                            .categories
                            .iter()
                            .any(|cat| cat.id == category_id && category_matches_section_id(cat, &header.id))
                )
            }) {
                state.selected_row = pos;
            }
        }
        SidebarMoveTarget::Channel { channel_id, .. } => {
            state.select_channel_row_if_visible(channel_id);
        }
    }
}
