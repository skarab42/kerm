//! Modal keyboard, paste, and confirmation handlers for custom sidebar category CRUD.

use kerm_chat_core::sidebar::{apply_confirmed_category_delete, validate_category_name};
use kerm_tui::event::KeyEvent;
use rust_i18n::t;

use super::{
    commit_category_rename, emit_create_category, quota_reached_message, set_input_modal_error,
};
use crate::{
    action::{
        Effect, PostEffect,
        overlays::{TextInputModalNav, dispatch_text_input_modal_nav, dispatch_yes_no_confirm},
        params::DeleteCategoryParams,
    },
    state::{AppState, CategoryInputMode, Overlay},
};

/// Handles keyboard input inside `Overlay::CategoryInput`.
pub(in crate::action) fn handle_category_input_key(
    state: &mut AppState,
    key: KeyEvent,
) -> Vec<Effect> {
    if matches!(&state.overlay, Overlay::CategoryInput(m) if m.submitting) {
        return Vec::new();
    }
    match dispatch_text_input_modal_nav(&mut state.keymap.common.nav, key) {
        TextInputModalNav::Confirm => return confirm_category_input(state),
        TextInputModalNav::Cancel => {
            state.dismiss_overlay();
            return Vec::new();
        }
        TextInputModalNav::Pending => return Vec::new(),
        TextInputModalNav::MoveUp | TextInputModalNav::NotMatched => {}
    }
    if let Overlay::CategoryInput(modal) = &mut state.overlay {
        crate::action::channel_manage::apply_line_modal_key(
            &mut modal.input,
            &mut modal.error,
            key,
        );
    }
    Vec::new()
}

/// Handles bracketed paste while `Overlay::CategoryInput` is open.
pub(in crate::action) fn paste_category_input(state: &mut AppState, text: &str) {
    if let Overlay::CategoryInput(modal) = &mut state.overlay
        && !modal.submitting
    {
        crate::action::channel_manage::apply_line_modal_paste(
            &mut modal.input,
            &mut modal.error,
            text,
        );
    }
}

/// Validates and submits `Overlay::CategoryInput` (Create or Rename).
pub(in crate::action) fn confirm_category_input(state: &mut AppState) -> Vec<Effect> {
    let (mode, raw_text) = match &state.overlay {
        Overlay::CategoryInput(modal) if !modal.submitting => {
            (modal.mode.clone(), modal.text().to_owned())
        }
        _ => return Vec::new(),
    };
    let Some(clean_name) = validate_category_name(&raw_text) else {
        set_input_modal_error(state, t!("category_crud.blank_name").into_owned());
        return Vec::new();
    };
    match mode {
        CategoryInputMode::Create => {
            if let Some(msg) = quota_reached_message(state) {
                set_input_modal_error(state, msg);
                return Vec::new();
            }
            let effects = emit_create_category(state, clean_name, true);
            if !effects.is_empty()
                && let Overlay::CategoryInput(modal) = &mut state.overlay
            {
                modal.submitting = true;
                modal.error = None;
            }
            effects
        }
        CategoryInputMode::Rename {
            category_id,
            original_name,
        } => {
            state.dismiss_overlay();
            if clean_name == original_name {
                return Vec::new();
            }
            commit_category_rename(state, &category_id, clean_name)
        }
    }
}

/// Handles keyboard input inside `Overlay::CategoryDeleteConfirm`.
pub(in crate::action) fn handle_category_delete_confirm_key(
    state: &mut AppState,
    key: KeyEvent,
) -> Vec<Effect> {
    dispatch_yes_no_confirm(state, key, confirm_delete_category)
}

/// Confirms `Overlay::CategoryDeleteConfirm`, optimistically removing the category.
pub(in crate::action) fn confirm_delete_category(state: &mut AppState) -> Vec<Effect> {
    let Overlay::CategoryDeleteConfirm(confirm) = state.take_overlay() else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    let rollback_categories = state.categories.clone();
    let rollback_order = state.category_order.clone();
    apply_confirmed_category_delete(
        &mut state.categories,
        &mut state.category_order,
        &confirm.category_id,
    );
    state.rebuild_sidebar();
    let mut effects = vec![Effect::Post(PostEffect::DeleteCategory(
        DeleteCategoryParams {
            generation: state.workspace_generation,
            subdomain,
            team_id,
            category_id: confirm.category_id,
            display_name: confirm.display_name,
            rollback_categories,
            rollback_order,
        },
    ))];
    effects.extend(crate::action::notify::sync_window_title(state));
    effects
}
