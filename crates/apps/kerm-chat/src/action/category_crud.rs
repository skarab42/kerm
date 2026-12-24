//! Custom sidebar category CRUD actions: Create, Rename, Delete, and kSuite quota checks.

mod modal;

use kerm_chat_api::models::channel::{ChannelCategory, CreateChannelCategoryRequest};
use kerm_chat_core::{
    lookup::find_custom_category_by_query,
    sidebar::{
        apply_confirmed_categories_update, apply_confirmed_category_delete,
        category_matches_section_id, category_quota_reached, custom_section_id,
        validate_category_name,
    },
};
use rust_i18n::t;

pub(super) use self::modal::{
    confirm_category_input, confirm_delete_category, handle_category_delete_confirm_key,
    handle_category_input_key, paste_category_input,
};
use super::{
    Effect, PostEffect, WorkspaceAction,
    category_manage::rollback_sidebar_mutation,
    params::{CategoryUpdateOrigin, CategoryUpdateParams, CreateCategoryParams},
};
use crate::{
    format::sanitize_terminal_text,
    state::{
        AppState, CategoryDeleteConfirmState, CategoryInputModalState, CategoryInputMode, Overlay,
    },
};

/// Dispatches `CategoryCreated`, `CategoryCreateFailed`, `CategoryDeleted`, and
/// `CategoryDeleteFailed` workspace actions.
pub(super) fn reduce_category_crud_action(
    state: &mut AppState,
    action: WorkspaceAction,
) -> Vec<Effect> {
    match action {
        WorkspaceAction::CategoryCreated {
            generation,
            category,
        } => apply_category_created(state, generation, category),
        WorkspaceAction::CategoryCreateFailed {
            generation,
            from_modal,
            message,
        } => apply_category_create_failed(state, generation, from_modal, message),
        WorkspaceAction::CategoryDeleted {
            generation,
            category_id,
            display_name,
        } => apply_category_deleted(state, generation, &category_id, &display_name),
        WorkspaceAction::CategoryDeleteFailed {
            generation,
            rollback_categories,
            rollback_order,
            message,
        } => rollback_sidebar_mutation(state, generation, message, |s| {
            s.categories = rollback_categories;
            s.category_order = rollback_order;
        }),
        _ => Vec::new(),
    }
}

/// Opens `Overlay::CategoryInput` in Create mode (`c` in sidebar), enforcing kSuite quota first.
pub(super) fn open_create_category_modal(state: &mut AppState) -> Vec<Effect> {
    if let Some(msg) = quota_reached_message(state) {
        state.set_error(msg);
        return Vec::new();
    }
    state.open_overlay(Overlay::CategoryInput(Box::new(
        CategoryInputModalState::open_create(),
    )));
    Vec::new()
}

/// Opens `Overlay::CategoryInput` in Rename mode (`r` / `F2` on a custom category header).
pub(super) fn open_rename_selected_category_modal(state: &mut AppState) -> Vec<Effect> {
    let Some(cat) = selected_custom_category(state) else {
        return Vec::new();
    };
    let (id, name) = (cat.id.clone(), cat.display_name.clone());
    state.open_overlay(Overlay::CategoryInput(Box::new(
        CategoryInputModalState::open_rename(id, name),
    )));
    Vec::new()
}

/// Opens `Overlay::CategoryDeleteConfirm` (`d` / `Delete` on a custom category header).
pub(super) fn open_delete_selected_category_modal(state: &mut AppState) -> Vec<Effect> {
    let Some(cat) = selected_custom_category(state) else {
        return Vec::new();
    };
    state.open_overlay(Overlay::CategoryDeleteConfirm(CategoryDeleteConfirmState {
        category_id: cat.id.clone(),
        display_name: cat.display_name.clone(),
    }));
    Vec::new()
}

/// Executes `/category create <name>`.
pub(super) fn cmd_category_create(state: &mut AppState, name: &str) -> Vec<Effect> {
    let Some(clean_name) = validate_category_name(name) else {
        state.set_error(t!("category_crud.blank_name").into_owned());
        return Vec::new();
    };
    if let Some(msg) = quota_reached_message(state) {
        state.set_error(msg);
        return Vec::new();
    }
    emit_create_category(state, clean_name, false)
}

/// Executes `/category rename <old> <new>`.
pub(super) fn cmd_category_rename(
    state: &mut AppState,
    target: &str,
    new_name: &str,
) -> Vec<Effect> {
    let Some(clean_new) = validate_category_name(new_name) else {
        state.set_error(t!("category_crud.blank_name").into_owned());
        return Vec::new();
    };
    let Some((cat_id, current_name)) = find_custom_category_by_query(&state.categories, target)
        .map(|cat| (cat.id.clone(), cat.display_name.clone()))
    else {
        return custom_category_not_found(state, target);
    };
    if clean_new == current_name {
        return Vec::new();
    }
    commit_category_rename(state, &cat_id, clean_new)
}

/// Executes `/category delete <name>`, opening the confirmation modal for the matched category.
pub(super) fn cmd_category_delete(state: &mut AppState, target: &str) -> Vec<Effect> {
    let Some((cat_id, display_name)) = find_custom_category_by_query(&state.categories, target)
        .map(|cat| (cat.id.clone(), cat.display_name.clone()))
    else {
        return custom_category_not_found(state, target);
    };
    state.open_overlay(Overlay::CategoryDeleteConfirm(CategoryDeleteConfirmState {
        category_id: cat_id,
        display_name,
    }));
    Vec::new()
}

fn apply_category_created(
    state: &mut AppState,
    generation: u64,
    category: ChannelCategory,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let cat_id = category.id.clone();
    let section_id = custom_section_id(&cat_id);
    let label = sanitize_terminal_text(&category.display_name);
    apply_confirmed_categories_update(&mut state.categories, vec![category]);
    if !state.category_order.iter().any(|id| id == &cat_id) {
        state.category_order.push(cat_id);
    }
    state.rebuild_sidebar();
    state.select_sidebar_section_header(&section_id);
    if matches!(
        &state.overlay,
        Overlay::CategoryInput(m) if m.mode == CategoryInputMode::Create
    ) {
        state.dismiss_overlay();
    }
    state.set_info(t!("category_crud.created", name = label.as_str()).into_owned());
    Vec::new()
}

fn apply_category_create_failed(
    state: &mut AppState,
    generation: u64,
    from_modal: bool,
    message: String,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if from_modal
        && matches!(
            &state.overlay,
            Overlay::CategoryInput(m) if m.mode == CategoryInputMode::Create
        )
    {
        set_input_modal_error(state, message);
        return Vec::new();
    }
    state.set_error(message);
    Vec::new()
}

fn apply_category_deleted(
    state: &mut AppState,
    generation: u64,
    category_id: &str,
    display_name: &str,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if apply_confirmed_category_delete(
        &mut state.categories,
        &mut state.category_order,
        category_id,
    ) {
        state.rebuild_sidebar();
    }
    let label = sanitize_terminal_text(display_name);
    state.set_info(t!("category_crud.deleted", name = label.as_str()).into_owned());
    super::notify::sync_window_title(state)
        .into_iter()
        .collect()
}

fn selected_custom_category(state: &AppState) -> Option<&ChannelCategory> {
    let section_id = state.selected_section_id()?;
    state
        .categories
        .iter()
        .find(|cat| cat.kind == "custom" && category_matches_section_id(cat, section_id))
}

fn quota_reached_message(state: &AppState) -> Option<String> {
    if !category_quota_reached(&state.categories, state.sidebar_categories_limit) {
        return None;
    }
    let limit = state.sidebar_categories_limit.unwrap_or(0);
    Some(t!("category_crud.quota_reached", limit = limit).into_owned())
}

fn emit_create_category(state: &AppState, name: String, from_modal: bool) -> Vec<Effect> {
    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        return Vec::new();
    };
    let team_id = server.effective_team_id();
    let request = CreateChannelCategoryRequest::custom(me.id, team_id, name, Vec::new());
    vec![Effect::Post(PostEffect::CreateCategory(
        CreateCategoryParams {
            generation: state.workspace_generation,
            subdomain: server.name.clone(),
            team_id,
            request,
            from_modal,
            quota_limit: state.sidebar_categories_limit,
        },
    ))]
}

fn commit_category_rename(
    state: &mut AppState,
    category_id: &str,
    new_name: String,
) -> Vec<Effect> {
    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    let user_id = me.id;
    let Some(cat) = state
        .categories
        .iter_mut()
        .find(|c| c.kind == "custom" && c.id == category_id)
    else {
        return Vec::new();
    };
    let previous_name = std::mem::replace(&mut cat.display_name, new_name.clone());
    let request = cat
        .to_update_request(user_id, team_id, None, None)
        .with_display_name(new_name);
    let req_team_id = request.team_id;
    state.rebuild_sidebar();
    vec![Effect::Post(PostEffect::UpdateCategory(
        CategoryUpdateParams {
            generation: state.workspace_generation,
            subdomain,
            team_id: req_team_id,
            category: request,
            rollback_collapsed: None,
            rollback_display_name: Some(previous_name),
            rollback_sorting: None,
            origin: CategoryUpdateOrigin::Rename,
        },
    ))]
}

fn custom_category_not_found(state: &mut AppState, query: &str) -> Vec<Effect> {
    let safe = sanitize_terminal_text(query.trim());
    state.set_error(t!("category_crud.not_found", query = safe.as_str()).into_owned());
    Vec::new()
}

fn set_input_modal_error(state: &mut AppState, message: String) {
    if let Overlay::CategoryInput(modal) = &mut state.overlay {
        modal.submitting = false;
        modal.error = Some(message);
    }
}
