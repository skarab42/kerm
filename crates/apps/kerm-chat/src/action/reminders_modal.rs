//! `/reminders` modal overlay: open, async load/delete results, keyboard & mouse navigation.

use std::collections::HashSet;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_core::{
    loader::{LoadError, LoadedReminders},
    permalink::resolve_post_jump_target,
};
use kerm_tui::{CommonNavAction, DispatchOutcome};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    Effect, PostEffect, QueryEffect,
    jump::apply_resolved_jump_target,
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
    if key.modifiers == KeyModifiers::NONE && matches!(key.code, KeyCode::Esc | KeyCode::Char('q'))
    {
        state.dismiss_overlay();
        return Vec::new();
    }
    if key.modifiers == KeyModifiers::CONTROL {
        match key.code {
            KeyCode::Char('p') => move_reminders_selection(state, -1),
            KeyCode::Char('n') => move_reminders_selection(state, 1),
            _ => {}
        }
        return Vec::new();
    }
    if let Some(effects) = dispatch_reminders_shortcut(state, key) {
        return effects;
    }
    if let DispatchOutcome::Matched(nav) = state.keymap.common.nav.dispatch(key) {
        match nav {
            CommonNavAction::MoveUp => move_reminders_selection(state, -1),
            CommonNavAction::MoveDown => move_reminders_selection(state, 1),
            CommonNavAction::Confirm => return open_selected_reminder(state),
            CommonNavAction::Cancel => state.dismiss_overlay(),
            _ => {}
        }
    }
    Vec::new()
}

fn dispatch_reminders_shortcut(state: &mut AppState, key: KeyEvent) -> Option<Vec<Effect>> {
    match (key.code, key.modifiers) {
        (KeyCode::Up | KeyCode::Char('k'), KeyModifiers::NONE) => {
            move_reminders_selection(state, -1);
            Some(Vec::new())
        }
        (KeyCode::Down | KeyCode::Char('j'), KeyModifiers::NONE) => {
            move_reminders_selection(state, 1);
            Some(Vec::new())
        }
        (KeyCode::Home, KeyModifiers::NONE) => {
            if let Overlay::RemindersModal(modal) = &mut state.overlay {
                modal.select_first();
            }
            Some(Vec::new())
        }
        (KeyCode::End, KeyModifiers::NONE)
        | (KeyCode::Char('G'), KeyModifiers::NONE | KeyModifiers::SHIFT) => {
            if let Overlay::RemindersModal(modal) = &mut state.overlay {
                modal.select_last();
            }
            Some(Vec::new())
        }
        (KeyCode::Enter | KeyCode::Char('o'), KeyModifiers::NONE) => {
            Some(open_selected_reminder(state))
        }
        (KeyCode::Char('d') | KeyCode::Delete, KeyModifiers::NONE) => {
            Some(delete_selected_reminder(state))
        }
        _ => None,
    }
}

/// Moves the selected reminder row by `delta` (also used by mouse wheel).
pub(super) fn move_reminders_selection(state: &mut AppState, delta: isize) {
    let Overlay::RemindersModal(modal) = &mut state.overlay else {
        return;
    };
    if !modal.loading {
        modal.move_selection(delta);
    }
}

/// Selects row `idx` and opens/jumps to its target post (used by mouse click).
pub(super) fn click_reminders_row(state: &mut AppState, idx: usize) -> Vec<Effect> {
    if let Overlay::RemindersModal(modal) = &mut state.overlay {
        if modal.loading || idx >= modal.entries.len() {
            return Vec::new();
        }
        modal.selected = idx;
    }
    open_selected_reminder(state)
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
