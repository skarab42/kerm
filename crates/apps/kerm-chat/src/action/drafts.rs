//! Server-synced composer draft flush, restore, open, and delete action helpers.

use kerm_chat_api::{Subdomain, models::post::PostPriority};
pub(crate) use kerm_chat_core::drafts::DraftClearPolicy;
use kerm_chat_core::{drafts::DraftSyncAction, messages::normalize_scoped_priority};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    Effect, PostEffect,
    jump::jump_to_post,
    params::{DeleteDraftParams, UpsertDraftParams},
    workspace::open_channel_by_id,
};
use crate::state::{AppState, DraftEntry, FocusPane};

/// Failure payload for a server-synced draft deletion so the reducer can restore and retry it.
#[derive(Debug)]
pub(crate) struct DraftDeleteFailure {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) user_id: Uuid,
    pub(crate) channel_id: Uuid,
    pub(crate) root_id: Option<Uuid>,
    pub(crate) message: String,
    pub(crate) priority: Option<PostPriority>,
    pub(crate) update_at: u64,
}

/// Flushes the active channel's composer text into local + remote draft state.
///
/// No-op while editing an existing channel post.
pub(super) fn sync_channel_draft(state: &mut AppState) -> Vec<Effect> {
    if state.is_editing_in(false) || state.is_previewing_channel() {
        return Vec::new();
    }
    let Some(channel_id) = state.active_channel_id else {
        return Vec::new();
    };
    let text = state.composer.lines().join("\n");
    let priority = state.composer_priority.to_api_priority();
    let sync = state.drafts.sync_channel_value(channel_id, &text, priority);
    apply_draft_sync_action(state, channel_id, None, sync)
}

/// Flushes the open thread's reply composer text into local + remote draft state.
///
/// No-op while editing an existing thread post.
pub(super) fn sync_thread_draft(state: &mut AppState) -> Vec<Effect> {
    if state.is_editing_in(true) || state.is_thread_previewing() {
        return Vec::new();
    }
    let Some((channel_id, root_id, text)) = state.thread.as_deref().map(|t| {
        (
            t.session.channel_id,
            t.session.root_post_id,
            t.composer.lines().join("\n"),
        )
    }) else {
        return Vec::new();
    };
    let sync = state
        .drafts
        .sync_value(channel_id, Some(root_id), &text, None);
    apply_draft_sync_action(state, channel_id, Some(root_id), sync)
}

/// Flushes both the open thread draft and the active channel draft before switching channels.
pub(crate) fn flush_active_drafts(state: &mut AppState) -> Vec<Effect> {
    let mut effects = sync_thread_draft(state);
    effects.extend(sync_channel_draft(state));
    effects
}

/// Closes the open thread panel after syncing its reply composer draft.
pub(super) fn close_thread_with_draft_sync(state: &mut AppState) -> Vec<Effect> {
    let effects = sync_thread_draft(state);
    state.close_thread();
    effects
}

/// Deletes `(channel_id, root_id)`'s saved draft after a successful send only when `policy`
/// permits it and no newer unrelated draft has replaced the submitted content.
pub(super) fn clear_sent_draft_if_unchanged(
    state: &mut AppState,
    channel_id: Uuid,
    root_id: Option<Uuid>,
    policy: &DraftClearPolicy,
    sent_message: &str,
) -> Vec<Effect> {
    let Some(removed) = state
        .drafts
        .take_if_unchanged(channel_id, root_id, policy, sent_message)
    else {
        return Vec::new();
    };
    state.clamp_drafts_view_selection();
    state.rebuild_sidebar();
    emit_delete_draft(state, channel_id, root_id, removed)
}

/// Removes any saved draft for `(channel_id, root_id)` locally and emits `DeleteDraft` if present.
pub(super) fn clear_draft_and_emit(
    state: &mut AppState,
    channel_id: Uuid,
    root_id: Option<Uuid>,
) -> Vec<Effect> {
    let Some(removed) = state.take_local_draft(channel_id, root_id) else {
        return Vec::new();
    };
    emit_delete_draft(state, channel_id, root_id, removed)
}

fn emit_delete_draft(
    state: &AppState,
    channel_id: Uuid,
    root_id: Option<Uuid>,
    removed: DraftEntry,
) -> Vec<Effect> {
    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        return Vec::new();
    };
    vec![Effect::Post(PostEffect::DeleteDraft(DeleteDraftParams {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        user_id: me.id,
        channel_id,
        root_id,
        message: removed.message,
        priority: removed.priority,
        update_at: removed.update_at,
    }))]
}

/// Restores a draft whose server `DELETE` failed (scoped to the active generation, workspace,
/// and authenticated user) and surfaces a visible error banner without repopulating any composer.
pub(super) fn handle_draft_delete_failed(
    state: &mut AppState,
    failure: DraftDeleteFailure,
) -> Vec<Effect> {
    if failure.generation != state.workspace_generation {
        return Vec::new();
    }
    let same_workspace = state
        .active_server()
        .is_some_and(|server| server.name == failure.subdomain);
    let same_user = state.me.as_ref().is_some_and(|me| me.id == failure.user_id);
    if !same_workspace || !same_user {
        return Vec::new();
    }
    let entry = DraftEntry {
        channel_id: failure.channel_id,
        root_id: failure.root_id,
        message: failure.message,
        priority: normalize_scoped_priority(failure.root_id, failure.priority),
        update_at: failure.update_at,
        delete_failed: true,
    };
    if state.drafts.restore_failed_delete(entry) {
        state.rebuild_sidebar();
        let msg = state
            .keymap
            .drafts
            .primary_key(crate::keymap::ChatDraftsAction::Delete)
            .map_or_else(
                || t!("error.draft_delete_failed_no_key").into_owned(),
                |key| t!("error.draft_delete_failed", key = key.as_str()).into_owned(),
            );
        state.set_error(msg);
    }
    Vec::new()
}

/// Opens a sidebar draft row, restoring its channel or thread and focusing the composer.
pub(super) fn open_draft_entry(state: &mut AppState, draft: &DraftEntry) -> Vec<Effect> {
    if !state.channels.iter().any(|ch| ch.id == draft.channel_id) {
        state.set_error(t!("messages.jump_channel_unavailable").into_owned());
        return Vec::new();
    }
    if let Some(root_id) = draft.root_id {
        let effects = jump_to_post(state, draft.channel_id, root_id, Some(root_id));
        state.focus = FocusPane::ThreadComposer;
        state.sync_composer_focus();
        return effects;
    }
    let effects = open_channel_by_id(state, draft.channel_id);
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    effects
}

pub(super) fn clear_matching_composer(state: &mut AppState, draft: &DraftEntry) {
    match draft.root_id {
        None => {
            if state.active_channel_id == Some(draft.channel_id) && !state.is_editing_in(false) {
                state.clear_composer();
                state.composer_priority.reset();
            }
        }
        Some(root_id) => {
            if state.thread.as_deref().is_some_and(|t| {
                t.session.channel_id == draft.channel_id && t.session.root_post_id == root_id
            }) && !state.is_editing_in(true)
            {
                state.clear_thread_composer();
            }
        }
    }
}

fn apply_draft_sync_action(
    state: &mut AppState,
    channel_id: Uuid,
    root_id: Option<Uuid>,
    sync: DraftSyncAction,
) -> Vec<Effect> {
    match sync {
        DraftSyncAction::None => Vec::new(),
        DraftSyncAction::Delete(removed) => {
            state.clamp_drafts_view_selection();
            state.rebuild_sidebar();
            emit_delete_draft(state, channel_id, root_id, removed)
        }
        DraftSyncAction::Upsert { message, priority } => {
            state.rebuild_sidebar();
            let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
                return Vec::new();
            };
            vec![Effect::Post(PostEffect::UpsertDraft(UpsertDraftParams {
                generation: state.workspace_generation,
                subdomain: server.name.clone(),
                user_id: me.id,
                channel_id,
                root_id,
                message,
                priority,
            }))]
        }
    }
}
