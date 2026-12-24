//! Category sort mode picker and `/category sort` command handlers.

use kerm_chat_api::models::channel::{CategorySorting, ChannelCategory};
use kerm_chat_core::sidebar::{
    category_matches_section_id, category_section_meta, effective_section_sorting,
    resolve_category_by_query,
};
use rust_i18n::t;

use crate::{
    action::{
        Effect, PostEffect,
        params::{CategoryUpdateOrigin, CategoryUpdateParams},
    },
    format::sanitize_terminal_text,
    state::{AppState, CategorySortModalState, Overlay},
};

/// Returns the localized display label for a [`CategorySorting`] mode.
#[must_use]
pub(crate) fn sorting_label(sorting: CategorySorting) -> String {
    match sorting {
        CategorySorting::Manual | CategorySorting::Default => {
            t!("category_ops.sort_manual").into_owned()
        }
        CategorySorting::Alphabetical => t!("category_ops.sort_alpha").into_owned(),
        CategorySorting::Recent => t!("category_ops.sort_recent").into_owned(),
    }
}

/// Returns the localized display label for a sidebar category `(kind, display_name)` pair.
#[must_use]
pub(crate) fn category_kind_label(kind: &str, display_name: &str) -> String {
    match kind {
        "favorites" => t!("move_channel.target_favorites").into_owned(),
        "channels" => t!("move_channel.target_channels").into_owned(),
        "direct_messages" => t!("move_channel.target_dms").into_owned(),
        _ => sanitize_terminal_text(display_name),
    }
}

/// Returns the localized display title for a server-backed [`ChannelCategory`].
pub(super) fn category_display_title(cat: &ChannelCategory) -> String {
    category_kind_label(&cat.kind, &cat.display_name)
}

/// Opens the sort mode picker modal (`s`) when a server-backed sidebar category header is selected.
pub(crate) fn open_sort_selected_category_modal(state: &mut AppState) -> Vec<Effect> {
    let Some(section_id) = state.selected_section_id().map(str::to_owned) else {
        return Vec::new();
    };
    let Some(cat) = state
        .categories
        .iter()
        .find(|c| category_matches_section_id(c, &section_id))
    else {
        return Vec::new();
    };
    let effective = effective_section_sorting(&section_id, cat.sorting);
    let title = category_display_title(cat);
    state.open_overlay(Overlay::CategorySort(CategorySortModalState::open(
        cat.id.clone(),
        title,
        effective,
    )));
    Vec::new()
}

/// Moves selection in [`Overlay::CategorySort`] by `delta` with wrap-around.
pub(crate) fn move_category_sort_picker(state: &mut AppState, delta: isize) {
    if let Overlay::CategorySort(modal) = &mut state.overlay {
        modal.move_by(delta);
    }
}

/// Closes [`Overlay::CategorySort`] and applies the chosen sort mode (no-op if unchanged).
pub(crate) fn confirm_category_sort_picker(state: &mut AppState) -> Vec<Effect> {
    let Overlay::CategorySort(modal) = state.take_overlay() else {
        return Vec::new();
    };
    let next = modal.selected_sorting();
    if next == modal.current {
        return Vec::new();
    }
    commit_category_sort(state, &modal.category_id, next)
}

/// Executes `/category sort <category> <manual|alpha|recent>`.
pub(crate) fn cmd_category_sort(
    state: &mut AppState,
    target: &str,
    sorting: CategorySorting,
) -> Vec<Effect> {
    let Some((cat_id, section_id, current_sorting)) =
        resolve_category_by_query(&state.categories, target).and_then(|cat| {
            let (sec_id, _) = category_section_meta(cat)?;
            Some((cat.id.clone(), sec_id, cat.sorting))
        })
    else {
        let safe = sanitize_terminal_text(target.trim());
        state.set_error(t!("cmd.category_target_not_found", query = safe.as_str()).into_owned());
        return Vec::new();
    };
    if effective_section_sorting(&section_id, current_sorting) == sorting {
        return Vec::new();
    }
    commit_category_sort(state, &cat_id, sorting)
}

fn commit_category_sort(
    state: &mut AppState,
    category_id: &str,
    sorting: CategorySorting,
) -> Vec<Effect> {
    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    let user_id = me.id;
    let Some(cat) = state.categories.iter_mut().find(|c| c.id == category_id) else {
        return Vec::new();
    };
    let previous_sorting = std::mem::replace(&mut cat.sorting, sorting);
    let request = cat
        .to_update_request(user_id, team_id, None, None)
        .with_sorting(sorting);
    let req_team_id = request.team_id;
    state.rebuild_sidebar();
    vec![Effect::Post(PostEffect::UpdateCategory(
        CategoryUpdateParams {
            generation: state.workspace_generation,
            subdomain,
            team_id: req_team_id,
            category: request,
            rollback_collapsed: None,
            rollback_display_name: None,
            rollback_sorting: Some(previous_sorting),
            origin: CategoryUpdateOrigin::Sort,
        },
    ))]
}
