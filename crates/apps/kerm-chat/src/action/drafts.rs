//! Server-synced composer draft flush, restore, open, and delete action helpers.

use rust_i18n::t;
use uuid::Uuid;

use super::{
    DeleteDraftParams, DraftClearPolicy, Effect, PostEffect, UpsertDraftParams, jump::jump_to_post,
    workspace::open_channel_by_id,
};
use crate::state::{AppState, DraftEntry, FocusPane};

/// Flushes the active channel's composer text into local + remote draft state.
///
/// No-op while editing an existing channel post.
pub(super) fn sync_channel_draft(state: &mut AppState) -> Vec<Effect> {
    if state.editing_post.is_some_and(|e| !e.in_thread) {
        return Vec::new();
    }
    let Some(channel_id) = state.active_channel_id else {
        return Vec::new();
    };
    let text = state.composer.lines().join("\n");
    if text.trim().is_empty() && state.protected_channel_draft == Some(channel_id) {
        return Vec::new();
    }
    state.protected_channel_draft = None;
    sync_draft_value(state, channel_id, None, &text)
}

/// Flushes the open thread's reply composer text into local + remote draft state.
///
/// No-op while editing an existing thread post.
pub(super) fn sync_thread_draft(state: &mut AppState) -> Vec<Effect> {
    if state.editing_post.is_some_and(|e| e.in_thread) {
        return Vec::new();
    }
    let Some((channel_id, root_id, text)) = state
        .thread
        .as_deref()
        .map(|t| (t.channel_id, t.root_post_id, t.composer.lines().join("\n")))
    else {
        return Vec::new();
    };
    sync_draft_value(state, channel_id, Some(root_id), &text)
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
    let DraftClearPolicy::IfUnchanged(snapshot) = policy else {
        return Vec::new();
    };
    let Some(current) = state.draft_message(channel_id, root_id) else {
        return Vec::new();
    };
    if snapshot.as_deref() == Some(current) || current.trim() == sent_message.trim() {
        clear_draft_and_emit(state, channel_id, root_id)
    } else {
        Vec::new()
    }
}

/// Removes any saved draft for `(channel_id, root_id)` locally and emits `DeleteDraft` if present.
pub(super) fn clear_draft_and_emit(
    state: &mut AppState,
    channel_id: Uuid,
    root_id: Option<Uuid>,
) -> Vec<Effect> {
    if !state.remove_local_draft(channel_id, root_id) {
        return Vec::new();
    }
    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        return Vec::new();
    };
    vec![Effect::Post(PostEffect::DeleteDraft(DeleteDraftParams {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        user_id: me.id,
        channel_id,
        root_id,
    }))]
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

/// Deletes the currently selected sidebar draft, clearing the matching open composer if active.
pub(super) fn delete_selected_draft(state: &mut AppState) -> Vec<Effect> {
    let Some(draft) = state.selected_draft_entry().cloned() else {
        return Vec::new();
    };
    let effects = clear_draft_and_emit(state, draft.channel_id, draft.root_id);
    match draft.root_id {
        None => {
            if state.active_channel_id == Some(draft.channel_id)
                && state.editing_post.is_none_or(|e| e.in_thread)
            {
                state.clear_composer();
            }
        }
        Some(root_id) => {
            if state
                .thread
                .as_deref()
                .is_some_and(|t| t.channel_id == draft.channel_id && t.root_post_id == root_id)
                && state.editing_post.is_none_or(|e| !e.in_thread)
            {
                state.clear_thread_composer();
            }
        }
    }
    state.set_info(t!("sidebar.draft_deleted").into_owned());
    effects
}

fn sync_draft_value(
    state: &mut AppState,
    channel_id: Uuid,
    root_id: Option<Uuid>,
    text: &str,
) -> Vec<Effect> {
    if text.trim().is_empty() {
        return clear_draft_and_emit(state, channel_id, root_id);
    }
    if !state.upsert_local_draft(channel_id, root_id, text.to_owned()) {
        return Vec::new();
    }
    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        return Vec::new();
    };
    vec![Effect::Post(PostEffect::UpsertDraft(UpsertDraftParams {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        user_id: me.id,
        channel_id,
        root_id,
        message: text.to_owned(),
    }))]
}
