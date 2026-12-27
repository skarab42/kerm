//! Channel and custom sidebar category mute/unmute command and state transitions.

use kerm_chat_api::{
    UpdateChannelNotifyPropsRequest,
    models::channel::{CategorySorting, ChannelCategory},
};
use kerm_chat_core::{
    lookup::channel_display_label as core_channel_display_label,
    sidebar::{
        CategoryRollbackPatch, MuteLookup, ResolvedMuteTarget, SingleCategoryMutation,
        apply_category_rollback, apply_confirmed_category_update, blocking_muted_category,
        resolve_mute_target as core_resolve_mute_target,
    },
};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    Effect, PostEffect,
    composer_submit::ComposerTarget,
    params::{
        CategoryUpdateOrigin, CategoryUpdateParams, ChannelNotifyOrigin, ChannelNotifyPropsParams,
    },
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, CategoryCollapseChange, SidebarMuteTarget},
};

/// Executes `/mute [target]` or `/unmute [target]`.
pub(super) fn cmd_mute(
    state: &mut AppState,
    target: ComposerTarget,
    arg: Option<String>,
    muted: bool,
) -> Vec<Effect> {
    let Some(query) = arg else {
        let Some(channel_id) = target.channel_id(state) else {
            return Vec::new();
        };
        return request_channel_mute(state, channel_id, muted);
    };
    resolve_mute_target(state, &query, muted)
}

/// Toggles mute state for the currently selected sidebar channel or custom category (`m`).
pub(super) fn toggle_selected_sidebar_mute(state: &mut AppState) -> Vec<Effect> {
    match state.selected_sidebar_mute_target() {
        Some(SidebarMuteTarget::Channel { id, muted }) => request_channel_mute(state, id, !muted),
        Some(SidebarMuteTarget::Category { id, muted }) => {
            request_category_mute(state, &id, !muted)
        }
        None => Vec::new(),
    }
}

fn resolve_mute_target(state: &mut AppState, query: &str, muted: bool) -> Vec<Effect> {
    let trimmed = query.trim();
    let lookup = MuteLookup {
        channel_entries: &state.channel_entries,
        categories: &state.categories,
        users: &state.users,
        me_id: state.me.as_ref().map(|m| m.id),
    };
    match core_resolve_mute_target(trimmed, &lookup) {
        Some(ResolvedMuteTarget::Channel(id)) => request_channel_mute(state, id, muted),
        Some(ResolvedMuteTarget::Category(cat_id)) => request_category_mute(state, &cat_id, muted),
        None => target_not_found(state, trimmed),
    }
}

fn target_not_found(state: &mut AppState, query: &str) -> Vec<Effect> {
    let safe = sanitize_terminal_text(query);
    state.set_error(t!("cmd.mute_target_not_found", query = safe.as_str()).into_owned());
    Vec::new()
}

pub(super) fn request_channel_mute(
    state: &mut AppState,
    channel_id: Uuid,
    muted: bool,
) -> Vec<Effect> {
    if !muted
        && let Some(cat) = blocking_muted_category(channel_id, &state.members, &state.categories)
    {
        let ch_name = channel_display_label(state, channel_id);
        let cat_name = sanitize_terminal_text(&cat.display_name);
        state.set_info(
            t!(
                "cmd.channel_muted_by_category",
                channel = ch_name.as_str(),
                category = cat_name.as_str()
            )
            .into_owned(),
        );
        return Vec::new();
    }

    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        return Vec::new();
    };
    vec![Effect::Post(PostEffect::UpdateChannelNotifyProps(
        ChannelNotifyPropsParams {
            generation: state.workspace_generation,
            subdomain: server.name.clone(),
            request: UpdateChannelNotifyPropsRequest::for_mute(channel_id, me.id, muted),
            origin: ChannelNotifyOrigin::MuteToggle,
        },
    ))]
}

/// Builds a `PUT .../categories/:id` effect for an optimistic server-backed category collapse.
pub(super) fn category_collapse_effects(
    state: &AppState,
    change: Option<CategoryCollapseChange>,
) -> Vec<Effect> {
    let Some(change) = change else {
        return Vec::new();
    };
    let Some(cat) = state
        .categories
        .iter()
        .find(|cat| cat.id == change.category_id)
    else {
        return Vec::new();
    };
    build_category_update_effect(
        state,
        cat,
        (None, None),
        Some(change.previous_collapsed),
        CategoryUpdateOrigin::Collapse,
    )
    .into_iter()
    .collect()
}

fn request_category_mute(state: &AppState, cat_id: &str, muted: bool) -> Vec<Effect> {
    let Some(cat) = state
        .categories
        .iter()
        .find(|cat| cat.kind == "custom" && cat.id == cat_id)
    else {
        return Vec::new();
    };
    build_category_update_effect(
        state,
        cat,
        (None, Some(muted)),
        None,
        CategoryUpdateOrigin::Mute,
    )
    .into_iter()
    .collect()
}

fn build_category_update_effect(
    state: &AppState,
    cat: &ChannelCategory,
    (collapsed, muted): (Option<bool>, Option<bool>),
    rollback_collapsed: Option<bool>,
    origin: CategoryUpdateOrigin,
) -> Option<Effect> {
    let (server, me) = (state.active_server()?, state.me.as_ref()?);
    let request = cat.to_update_request(me.id, server.effective_team_id(), collapsed, muted);
    let team_id = request.team_id;
    Some(Effect::Post(PostEffect::UpdateCategory(
        CategoryUpdateParams {
            generation: state.workspace_generation,
            subdomain: server.name.clone(),
            team_id,
            category: request,
            rollback_collapsed,
            rollback_display_name: None,
            rollback_sorting: None,
            origin,
        },
    )))
}

/// Applies an optimistic single-category mutation, rebuilds the sidebar, and emits
/// `PostEffect::UpdateCategory` with its rollback patch.
pub(super) fn commit_single_category_mutation(
    state: &mut AppState,
    origin: CategoryUpdateOrigin,
    mutate: impl FnOnce(&mut [ChannelCategory], Uuid, Uuid) -> Option<SingleCategoryMutation>,
) -> Vec<Effect> {
    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    let user_id = me.id;
    let Some(mutation) = mutate(&mut state.categories, user_id, team_id) else {
        return Vec::new();
    };
    let req_team_id = mutation.request.team_id;
    state.rebuild_sidebar();
    vec![Effect::Post(PostEffect::UpdateCategory(
        CategoryUpdateParams {
            generation: state.workspace_generation,
            subdomain,
            team_id: req_team_id,
            category: mutation.request,
            rollback_collapsed: mutation.rollback.collapsed,
            rollback_display_name: mutation.rollback.display_name,
            rollback_sorting: mutation.rollback.sorting,
            origin,
        },
    ))]
}

/// Applies a confirmed sidebar category update (`collapsed` and/or `muted`) and rebuilds the sidebar.
pub(super) fn apply_category_updated(
    state: &mut AppState,
    generation: u64,
    updated: ChannelCategory,
    origin: CategoryUpdateOrigin,
) -> Vec<Effect> {
    if generation != state.workspace_generation
        || super::sidebar_move::defer_if_sidebar_moving(state)
    {
        return Vec::new();
    }
    let muted = updated.muted;
    let sorting = updated.sorting;
    let label = super::category_ops::category_kind_label(&updated.kind, &updated.display_name);
    apply_confirmed_category_update(&mut state.categories, updated);
    state.rebuild_sidebar();
    match origin {
        CategoryUpdateOrigin::Mute => {
            let msg = if muted {
                t!("cmd.category_muted", category = label.as_str()).into_owned()
            } else {
                t!("cmd.category_unmuted", category = label.as_str()).into_owned()
            };
            state.set_info(msg);
            super::notify::sync_window_title(state)
                .into_iter()
                .collect()
        }
        CategoryUpdateOrigin::Rename => {
            state.set_info(t!("category_crud.renamed", name = label.as_str()).into_owned());
            Vec::new()
        }
        CategoryUpdateOrigin::Sort => {
            let mode = super::category_ops::sorting_label(sorting);
            state.set_info(
                t!(
                    "category_ops.sorted",
                    category = label.as_str(),
                    mode = mode.as_str()
                )
                .into_owned(),
            );
            Vec::new()
        }
        CategoryUpdateOrigin::Collapse => Vec::new(),
    }
}

/// Rolls back an optimistic sidebar category collapse, rename, or sort when
/// `PUT .../categories/:id` fails.
pub(super) fn apply_category_update_failed(
    state: &mut AppState,
    generation: u64,
    category_id: &str,
    (rollback_collapsed, rollback_display_name, rollback_sorting): (
        Option<bool>,
        Option<String>,
        Option<CategorySorting>,
    ),
    message: String,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let aborted = super::sidebar_move::abort_sidebar_move_for_rollback(state);
    let patch = CategoryRollbackPatch {
        collapsed: rollback_collapsed,
        muted: None,
        display_name: rollback_display_name,
        sorting: rollback_sorting,
    };
    if apply_category_rollback(&mut state.categories, category_id, patch) || aborted {
        state.rebuild_sidebar();
    }
    state.set_error(message);
    Vec::new()
}

pub(super) fn channel_display_label(state: &AppState, channel_id: Uuid) -> String {
    let raw = core_channel_display_label(&state.channel_entries, &state.channels, channel_id)
        .unwrap_or_else(|| t!("cmd.channel_fallback").into_owned());
    sanitize_terminal_text(&raw)
}
