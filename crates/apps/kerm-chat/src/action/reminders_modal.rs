//! `/reminders` modal overlay: open, async load/delete results, keyboard & mouse navigation.

use std::collections::HashSet;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_core::{
    loader::{LoadError, LoadedReminders},
    permalink::resolve_post_jump_target,
};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    Effect, PostEffect, QueryEffect,
    jump::apply_resolved_jump_target,
    overlays::{ListModalNav, dispatch_list_modal_nav},
    params::{DeleteReminderParams, LoadRemindersParams},
};
use crate::state::{AppState, Overlay, RemindersModalState};

/// Opens `Overlay::RemindersModal` in loading state and requests active reminders from kChat.
pub(super) fn open_reminders_modal(state: &mut AppState) -> Vec<Effect> {
    let effects = load_reminders_effect(state);
    if !effects.is_empty() {
        state.open_overlay(Overlay::RemindersModal(Box::new(
            RemindersModalState::loading(),
        )));
    }
    effects
}

/// Builds a `LoadReminders` query effect for the active workspace, if any.
pub(super) fn load_reminders_effect(state: &AppState) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let generation = state.workspace_generation;
    let known_user_ids: HashSet<Uuid> = state
        .users
        .keys()
        .copied()
        .chain(state.me.as_ref().map(|m| m.id))
        .collect();

    vec![Effect::Query(QueryEffect::LoadReminders(
        LoadRemindersParams {
            generation,
            subdomain,
            known_user_ids,
        },
    ))]
}

/// Applies the async result of `GET /api/v4/users/me/reminders` + post/author hydration.
pub(super) fn handle_reminders_loaded(
    state: &mut AppState,
    generation: u64,
    result: Result<Box<LoadedReminders>, LoadError>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    match result {
        Ok(loaded) => {
            state.insert_users(loaded.users);
            if let Overlay::RemindersModal(modal) = &mut state.overlay {
                modal.loading = false;
                modal.entries = loaded.entries;
                modal.error = None;
                modal.clamp_selected();
            }
        }
        Err(err) => {
            let msg = crate::i18n::format_load_error(&err);
            if let Overlay::RemindersModal(modal) = &mut state.overlay {
                modal.loading = false;
                modal.error = Some(msg);
            } else {
                state.set_error(msg);
            }
        }
    }
    Vec::new()
}

/// Applies the async result of `DELETE /api/v4/users/me/reminders/{reminder_id}`.
pub(super) fn handle_reminder_deleted(
    state: &mut AppState,
    generation: u64,
    reminder_id: Uuid,
    result: Result<(), LoadError>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if let Overlay::RemindersModal(modal) = &mut state.overlay
        && modal.deleting_id == Some(reminder_id)
    {
        modal.deleting_id = None;
    }
    match result {
        Ok(()) => {
            if let Overlay::RemindersModal(modal) = &mut state.overlay {
                modal.entries.retain(|entry| entry.id != reminder_id);
                modal.clamp_selected();
                modal.error = None;
            }
            state.set_info(t!("reminders.cancel_success").into_owned());
        }
        Err(err) => {
            let msg = crate::i18n::format_load_error(&err);
            if let Overlay::RemindersModal(modal) = &mut state.overlay {
                modal.error = Some(msg.clone());
            }
            state.set_error(msg);
        }
    }
    Vec::new()
}

/// Handles keyboard input inside `Overlay::RemindersModal`.
pub(super) fn handle_reminders_modal_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match (key.code, key.modifiers) {
        (KeyCode::Char('o'), KeyModifiers::NONE) => return open_selected_reminder(state),
        (KeyCode::Char('d') | KeyCode::Delete, KeyModifiers::NONE) => {
            return delete_selected_reminder(state);
        }
        _ => {}
    }
    match dispatch_list_modal_nav(&mut state.keymap.common.nav, key) {
        ListModalNav::Dismiss => state.dismiss_overlay(),
        ListModalNav::Move(delta) => {
            if let Overlay::RemindersModal(modal) = &mut state.overlay
                && !modal.loading
            {
                modal.move_selection(delta);
            }
        }
        ListModalNav::First => {
            if let Overlay::RemindersModal(modal) = &mut state.overlay {
                modal.select_first();
            }
        }
        ListModalNav::Last => {
            if let Overlay::RemindersModal(modal) = &mut state.overlay {
                modal.select_last();
            }
        }
        ListModalNav::Confirm => return open_selected_reminder(state),
        ListModalNav::Unhandled => {}
    }
    Vec::new()
}

/// Jumps to the currently selected reminder's post, closing the modal first.
pub(super) fn open_selected_reminder(state: &mut AppState) -> Vec<Effect> {
    let maybe_post = match &state.overlay {
        Overlay::RemindersModal(modal) => {
            if modal.loading {
                return Vec::new();
            }
            let Some(entry) = modal.selected_entry() else {
                return Vec::new();
            };
            entry.post.clone()
        }
        _ => return Vec::new(),
    };
    let Some(post) = maybe_post else {
        state.set_info(t!("reminders.post_unavailable").into_owned());
        return Vec::new();
    };
    let resolved = resolve_post_jump_target(post.channel_id, &post, &state.channels);
    state.dismiss_overlay();
    apply_resolved_jump_target(state, resolved)
}

/// Cancels/deletes the currently selected reminder entry.
pub(super) fn delete_selected_reminder(state: &mut AppState) -> Vec<Effect> {
    let Some(subdomain) = state.active_server().map(|s| s.name.clone()) else {
        return Vec::new();
    };
    let generation = state.workspace_generation;
    let Overlay::RemindersModal(modal) = &mut state.overlay else {
        return Vec::new();
    };
    let Some(reminder_id) = (!modal.is_busy())
        .then(|| modal.selected_entry().map(|e| e.id))
        .flatten()
    else {
        return Vec::new();
    };
    modal.deleting_id = Some(reminder_id);
    modal.error = None;
    vec![Effect::Post(PostEffect::DeleteReminder(
        DeleteReminderParams {
            generation,
            subdomain,
            reminder_id,
        },
    ))]
}
