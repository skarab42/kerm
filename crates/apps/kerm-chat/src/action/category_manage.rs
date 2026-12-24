//! Sidebar category management actions: Favorite toggle, `Move to…` modal, `/fav`,
//! `/category move`, and category reordering with optimistic updates and rollback.

use kerm_chat_api::models::channel::ChannelCategory;
use kerm_chat_core::{
    command::CategoryCommand,
    sidebar::{
        MoveTarget, apply_confirmed_categories_update, apply_confirmed_category_order,
        apply_optimistic_categories_update, category_matches_section_id, eligible_move_targets,
        plan_favorite_toggle, plan_move_channel, plan_reorder_category, resolve_move_target,
    },
};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    Effect, PostEffect,
    composer_submit::ComposerTarget,
    mute::channel_display_label,
    params::{CategoriesUpdateOrigin, CategoriesUpdateParams, CategoryOrderUpdateParams},
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, MoveChannelModalState, Overlay},
};

/// Returns the localized display label for a [`MoveTarget`].
#[must_use]
pub(crate) fn move_target_label(target: &MoveTarget) -> String {
    match target.kind.as_str() {
        "favorites" => t!("move_channel.target_favorites").into_owned(),
        "channels" => t!("move_channel.target_channels").into_owned(),
        "direct_messages" => t!("move_channel.target_dms").into_owned(),
        _ => sanitize_terminal_text(&target.display_name),
    }
}

/// Toggles Favorite status for the channel currently highlighted in the sidebar (`f`).
pub(super) fn toggle_selected_sidebar_favorite(state: &mut AppState) -> Vec<Effect> {
    let Some(channel_id) = state.selected_channel_id() else {
        return Vec::new();
    };
    toggle_channel_favorite(state, channel_id)
}

/// Executes `/fav [channel]` (alias `/favorite`).
pub(super) fn cmd_fav(
    state: &mut AppState,
    target: ComposerTarget,
    arg: Option<String>,
) -> Vec<Effect> {
    let channel_id = if let Some(query) = arg {
        let Some(id) = resolve_channel_or_dm(state, &query) else {
            return not_found_error(state, false, &query);
        };
        id
    } else if let Some(id) = target.channel_id(state) {
        id
    } else {
        state.set_error(t!("cmd.fav_no_channel").into_owned());
        return Vec::new();
    };
    toggle_channel_favorite(state, channel_id)
}

/// Executes `/category <subcommand> ...` (Slice 2: `move <channel> <category>`).
pub(super) fn cmd_category(state: &mut AppState, cmd: CategoryCommand) -> Vec<Effect> {
    let CategoryCommand::Move { channel, category } = cmd else {
        state.set_error(t!("cmd.category_usage").into_owned());
        return Vec::new();
    };
    let Some(channel_id) = resolve_channel_or_dm(state, &channel) else {
        return not_found_error(state, false, &channel);
    };
    let Some(ch) = state.channels.iter().find(|c| c.id == channel_id).cloned() else {
        return Vec::new();
    };
    let targets = eligible_move_targets(&ch, &state.categories, &state.category_order);
    let Some(target) = resolve_move_target(&targets, &category).cloned() else {
        return not_found_error(state, true, &category);
    };
    if target.is_current {
        let ch_name = channel_display_label(state, channel_id);
        let cat_name = move_target_label(&target);
        state.set_info(
            t!(
                "cmd.channel_already_in_category",
                channel = ch_name.as_str(),
                category = cat_name.as_str()
            )
            .into_owned(),
        );
        return Vec::new();
    }
    execute_move_channel(state, channel_id, &target)
}

fn not_found_error(state: &mut AppState, is_target: bool, query: &str) -> Vec<Effect> {
    let safe = sanitize_terminal_text(query.trim());
    let msg = if is_target {
        t!("cmd.category_target_not_found", query = safe.as_str())
    } else {
        t!("cmd.category_channel_not_found", query = safe.as_str())
    };
    state.set_error(msg.into_owned());
    Vec::new()
}

/// Opens the `Move to…` modal picker for the channel highlighted in the sidebar (`M`).
pub(super) fn open_selected_sidebar_move_channel(state: &mut AppState) -> Vec<Effect> {
    let Some(channel_id) = state.selected_channel_id() else {
        return Vec::new();
    };
    let Some(channel) = state.channels.iter().find(|c| c.id == channel_id) else {
        return Vec::new();
    };
    let targets = eligible_move_targets(channel, &state.categories, &state.category_order);
    if targets.is_empty() {
        return Vec::new();
    }
    let label = channel_display_label(state, channel_id);
    state.open_overlay(Overlay::MoveChannel(Box::new(MoveChannelModalState::open(
        channel_id, label, targets,
    ))));
    Vec::new()
}

/// Moves selection in [`Overlay::MoveChannel`] by `delta` with wrap-around.
pub(super) fn move_channel_picker(state: &mut AppState, delta: isize) {
    if let Overlay::MoveChannel(modal) = &mut state.overlay {
        modal.move_by(delta);
    }
}

/// Closes [`Overlay::MoveChannel`] and moves the channel to the highlighted target (no-op if current).
pub(super) fn confirm_move_channel_picker(state: &mut AppState) -> Vec<Effect> {
    let Overlay::MoveChannel(modal) = state.take_overlay() else {
        return Vec::new();
    };
    let Some(target) = modal.targets.get(modal.selected) else {
        return Vec::new();
    };
    if target.is_current {
        return Vec::new();
    }
    execute_move_channel(state, modal.channel_id, target)
}

/// Reorders the currently highlighted server-backed sidebar category header by `delta` (`-1`/`+1`).
pub(super) fn reorder_selected_sidebar_category(state: &mut AppState, delta: isize) -> Vec<Effect> {
    let Some(section_id) = state.selected_section_id().map(str::to_owned) else {
        return Vec::new();
    };
    let Some(cat_id) = state
        .categories
        .iter()
        .find(|cat| category_matches_section_id(cat, &section_id))
        .map(|cat| cat.id.clone())
    else {
        return Vec::new();
    };
    let Some(next_order) =
        plan_reorder_category(&cat_id, delta, &state.categories, &state.category_order)
    else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    let rollback_order = state.category_order.clone();
    state.category_order.clone_from(&next_order);
    state.rebuild_sidebar();
    vec![Effect::Post(PostEffect::UpdateCategoryOrder(
        CategoryOrderUpdateParams {
            generation: state.workspace_generation,
            subdomain,
            team_id,
            order: next_order,
            rollback_order,
        },
    ))]
}

/// Applies confirmed batch category updates (`PUT .../categories`), rebuilds sidebar, and sets banner.
pub(super) fn apply_categories_updated(
    state: &mut AppState,
    generation: u64,
    updated: Vec<ChannelCategory>,
    origin: CategoriesUpdateOrigin,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    apply_confirmed_categories_update(&mut state.categories, updated);
    state.rebuild_sidebar();
    let msg = match origin {
        CategoriesUpdateOrigin::FavoriteToggle {
            channel_id,
            favorited,
        } => {
            let ch = channel_display_label(state, channel_id);
            if favorited {
                t!("cmd.channel_favorited", channel = ch.as_str()).into_owned()
            } else {
                t!("cmd.channel_unfavorited", channel = ch.as_str()).into_owned()
            }
        }
        CategoriesUpdateOrigin::MoveChannel {
            channel_id,
            target_label,
        } => {
            let ch = channel_display_label(state, channel_id);
            t!(
                "cmd.channel_moved",
                channel = ch.as_str(),
                category = target_label.as_str()
            )
            .into_owned()
        }
    };
    state.set_info(msg);
    super::notify::sync_window_title(state)
        .into_iter()
        .collect()
}

/// Applies the server-confirmed category display order (`PUT .../categories/order`).
pub(super) fn apply_category_order_updated(
    state: &mut AppState,
    generation: u64,
    order: Vec<String>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    apply_confirmed_category_order(&mut state.category_order, order);
    state.rebuild_sidebar();
    Vec::new()
}

/// Rolls back an optimistic sidebar category or order mutation when the API call fails.
pub(super) fn rollback_sidebar_mutation(
    state: &mut AppState,
    generation: u64,
    message: String,
    restore: impl FnOnce(&mut AppState),
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    restore(state);
    state.rebuild_sidebar();
    state.set_error(message);
    super::notify::sync_window_title(state)
        .into_iter()
        .collect()
}

fn toggle_channel_favorite(state: &mut AppState, channel_id: Uuid) -> Vec<Effect> {
    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        return Vec::new();
    };
    let Some(channel) = state.channels.iter().find(|c| c.id == channel_id) else {
        return Vec::new();
    };
    let was_favorited = state
        .categories
        .iter()
        .any(|c| c.kind == "favorites" && c.channel_ids.contains(&channel_id));
    let team_id = server.effective_team_id();
    let Some(updates) = plan_favorite_toggle(channel, &state.categories, me.id, team_id) else {
        return Vec::new();
    };
    commit_categories_update(
        state,
        updates,
        CategoriesUpdateOrigin::FavoriteToggle {
            channel_id,
            favorited: !was_favorited,
        },
    )
}

fn execute_move_channel(
    state: &mut AppState,
    channel_id: Uuid,
    target: &MoveTarget,
) -> Vec<Effect> {
    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        return Vec::new();
    };
    let team_id = server.effective_team_id();
    let Some(updates) = plan_move_channel(
        channel_id,
        &target.category_id,
        &state.categories,
        me.id,
        team_id,
    ) else {
        return Vec::new();
    };
    commit_categories_update(
        state,
        updates,
        CategoriesUpdateOrigin::MoveChannel {
            channel_id,
            target_label: move_target_label(target),
        },
    )
}

fn commit_categories_update(
    state: &mut AppState,
    updates: Vec<kerm_chat_api::models::channel::UpdateChannelCategoryRequest>,
    origin: CategoriesUpdateOrigin,
) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    let rollback_categories = state.categories.clone();
    apply_optimistic_categories_update(&mut state.categories, &updates);
    state.rebuild_sidebar();
    let mut effects = vec![Effect::Post(PostEffect::UpdateCategories(
        CategoriesUpdateParams {
            generation: state.workspace_generation,
            subdomain,
            team_id,
            categories: updates,
            rollback_categories,
            origin,
        },
    ))];
    effects.extend(super::notify::sync_window_title(state));
    effects
}

fn resolve_channel_or_dm(state: &AppState, query: &str) -> Option<Uuid> {
    kerm_chat_core::lookup::find_channel_or_dm(
        &state.channel_entries,
        &state.users,
        state.me.as_ref().map(|m| m.id),
        query,
    )
}
