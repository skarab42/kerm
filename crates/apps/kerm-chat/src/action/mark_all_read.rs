//! Global `Alt+Esc` mark-all-read trigger, confirmation modal handler, and completion reducer.

use crossterm::event::KeyEvent;
use kerm_chat_core::sidebar::is_channel_entry_unread;
use rust_i18n::t;
use uuid::Uuid;

use super::{
    Effect, PostEffect, QueryEffect, notify::sync_window_title, overlays::dispatch_yes_no_confirm,
    params::MarkAllReadParams, threads_view::refresh_threads_view,
};
use crate::state::{AppState, MarkAllReadConfirmState, Overlay};

/// Triggers the global mark-all-read flow (`Alt+Esc`).
///
/// Opens the confirmation modal when any channel or thread is unread; otherwise displays a quiet
/// info banner without opening a modal.
pub(super) fn trigger_mark_all_read(state: &mut AppState) -> Vec<Effect> {
    let channel_ids: Vec<Uuid> = state
        .channel_entries
        .iter()
        .filter(|entry| is_channel_entry_unread(entry))
        .map(|entry| entry.channel.id)
        .collect();
    let include_threads = state.threads_view.inbox.unread_threads_count > 0
        || state.threads_view.inbox.unread_threads_mentions > 0;
    if channel_ids.is_empty() && !include_threads {
        state.set_info(t!("mark_all_read.already_read").into_owned());
        return Vec::new();
    }
    state.open_overlay(Overlay::MarkAllReadConfirm(MarkAllReadConfirmState {
        channel_ids,
        include_threads,
    }));
    Vec::new()
}

/// Handles keyboard input while [`Overlay::MarkAllReadConfirm`] is open.
pub(super) fn handle_mark_all_read_confirm_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    dispatch_yes_no_confirm(state, key, confirm_mark_all_read)
}

/// Confirms the active [`Overlay::MarkAllReadConfirm`] modal and emits [`PostEffect::MarkAllRead`].
pub(super) fn confirm_mark_all_read(state: &mut AppState) -> Vec<Effect> {
    let generation = state.workspace_generation;
    let target = state
        .active_server()
        .map(|s| (s.name.clone(), s.effective_team_id()));
    match (state.take_overlay(), target) {
        (Overlay::MarkAllReadConfirm(confirm), Some((subdomain, team_id))) => {
            vec![Effect::Post(PostEffect::MarkAllRead(MarkAllReadParams {
                generation,
                subdomain,
                team_id,
                channel_ids: confirm.channel_ids,
                include_threads: confirm.include_threads,
            }))]
        }
        _ => Vec::new(),
    }
}

/// Emits `RefreshChannels` for the active workspace and refreshes the Threads view if open.
pub(super) fn refresh_channels_and_threads(state: &mut AppState, generation: u64) -> Vec<Effect> {
    let mut effects = Vec::new();
    if let Some(server) = state.active_server() {
        effects.push(Effect::Query(QueryEffect::RefreshChannels {
            generation,
            subdomain: server.name.clone(),
            team_id: server.effective_team_id(),
        }));
    }
    effects.extend(refresh_threads_view(state));
    effects
}

/// Reduces [`super::PostAction::MarkAllReadCompleted`], fencing by workspace generation.
pub(super) fn reduce_mark_all_read_completed(
    state: &mut AppState,
    generation: u64,
    failed_count: usize,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if failed_count == 0 {
        state.clear_unread_divider();
        state.set_info(t!("mark_all_read.done").into_owned());
    } else {
        state.set_error(t!("mark_all_read.partial_failed", count = failed_count).into_owned());
    }
    let mut effects = refresh_channels_and_threads(state, generation);
    if let Some(title) = sync_window_title(state) {
        effects.push(title);
    }
    effects
}
