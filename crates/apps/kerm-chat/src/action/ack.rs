//! Post acknowledgement / unacknowledgement flow and Acknowledgements Detail modal actions.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::models::post::PostAcknowledgement;
use kerm_chat_core::messages::{AckActionState, resolve_ack_action};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    Effect, PostEffect, QueryEffect,
    channel_preview::guard_preview_mutation,
    overlays::{ListModalNav, dispatch_list_modal_nav},
    params::SetPostAcknowledgementParams,
};
use crate::state::{AckDetailsModalState, AppState, Overlay};

/// Page step for `PageUp` / `PageDown` inside `Overlay::AckDetails`.
const ACK_MODAL_PAGE_STEP: isize = 8;

/// Acknowledges or unacknowledges the selected post in `Messages` or `ThreadMessages`.
pub(super) fn acknowledge_selected_post(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    selected_ack_target(state, in_thread, false)
        .map_or_else(Vec::new, |post_id| acknowledge_post_by_id(state, post_id))
}

/// Opens `Overlay::AckDetails` for the selected post in `Messages` or `ThreadMessages`.
pub(super) fn view_acknowledgements_selected_post(
    state: &mut AppState,
    in_thread: bool,
) -> Vec<Effect> {
    selected_ack_target(state, in_thread, true)
        .map_or_else(Vec::new, |post_id| open_ack_details_modal(state, post_id))
}

fn selected_ack_target(
    state: &mut AppState,
    in_thread: bool,
    require_ack_or_entries: bool,
) -> Option<Uuid> {
    let post = state.selected_post(in_thread)?;
    if post.is_ephemeral() {
        state.set_info(t!("messages.ephemeral_action_unsupported").into_owned());
        return None;
    }
    if require_ack_or_entries
        && !post.requests_acknowledgement()
        && post.acknowledgements().is_empty()
    {
        state.set_info(t!("messages.ack_not_requested").into_owned());
        return None;
    }
    Some(post.id)
}

/// Opens `Overlay::AckDetails` for `post_id` and requests profiles for any uncached acknowledgers.
pub(super) fn open_ack_details_modal(state: &mut AppState, post_id: Uuid) -> Vec<Effect> {
    state.open_overlay(Overlay::AckDetails(AckDetailsModalState {
        post_id,
        selected: 0,
    }));
    let missing = state.missing_acknowledger_user_ids(post_id);
    if missing.is_empty() {
        return Vec::new();
    }
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    vec![Effect::Query(QueryEffect::RefreshUsers {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        user_ids: missing,
    })]
}

/// Applies optimistic ack/unack for `post_id` according to `resolve_ack_action`.
pub(super) fn acknowledge_post_by_id(state: &mut AppState, post_id: Uuid) -> Vec<Effect> {
    let Some(me_id) = state.me.as_ref().map(|m| m.id) else {
        return Vec::new();
    };
    let now_ms = crate::format::current_unix_ms();
    let Some(action_state) = state
        .find_post_by_id(post_id)
        .map(|post| resolve_ack_action(post, me_id, now_ms))
    else {
        return Vec::new();
    };

    match action_state {
        AckActionState::NotRequested => {
            state.set_info(t!("messages.ack_not_requested").into_owned());
            Vec::new()
        }
        AckActionState::OwnPost => {
            if matches!(state.overlay, Overlay::AckDetails(_)) {
                Vec::new()
            } else {
                open_ack_details_modal(state, post_id)
            }
        }
        AckActionState::LockedAfterWindow { .. } => {
            state.set_info(t!("messages.ack_window_expired").into_owned());
            Vec::new()
        }
        AckActionState::CanAck => emit_ack_mutation(state, (post_id, me_id), true, now_ms, None),
        AckActionState::CanUnack { acknowledged_at } => {
            let prev = PostAcknowledgement {
                user_id: me_id,
                post_id,
                acknowledged_at,
            };
            emit_ack_mutation(state, (post_id, me_id), false, now_ms, Some(prev))
        }
    }
}

fn emit_ack_mutation(
    state: &mut AppState,
    (post_id, user_id): (Uuid, Uuid),
    acknowledged: bool,
    now_ms: u64,
    rollback: Option<PostAcknowledgement>,
) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let (subdomain, generation) = (server.name.clone(), state.workspace_generation);
    let request_id = state.ack_requests.start(post_id, rollback);
    if acknowledged {
        let ack = PostAcknowledgement {
            user_id,
            post_id,
            acknowledged_at: now_ms,
        };
        state.apply_acknowledgement_added_local(&ack);
    } else {
        state.apply_acknowledgement_removed_local(post_id, user_id);
    }
    vec![Effect::Post(PostEffect::SetPostAcknowledgement(
        SetPostAcknowledgementParams {
            generation,
            request_id,
            subdomain,
            user_id,
            post_id,
            acknowledged,
        },
    ))]
}

/// Applies the async result of acknowledging or unacknowledging a post, syncing the server
/// timestamp on success or rolling back the optimistic mutation on failure.
pub(super) fn handle_acknowledgement_completed(
    state: &mut AppState,
    (generation, request_id): (u64, u64),
    (post_id, user_id): (Uuid, Uuid),
    result: Result<Option<PostAcknowledgement>, String>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    match result {
        Ok(Some(ack)) => {
            if state.ack_requests.complete(&post_id, request_id) {
                state.apply_acknowledgement_added_local(&ack);
            }
        }
        Ok(None) => {
            state.ack_requests.complete(&post_id, request_id);
        }
        Err(message) => {
            if let Some(rollback) = state.ack_requests.take_rollback(&post_id, request_id) {
                match rollback {
                    Some(prev) => {
                        state.apply_acknowledgement_added_local(&prev);
                    }
                    None => {
                        state.apply_acknowledgement_removed_local(post_id, user_id);
                    }
                }
                state.set_error(message);
            }
        }
    }
    Vec::new()
}

/// Handles keyboard input while `Overlay::AckDetails` is open.
pub(super) fn handle_ack_details_modal_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let Overlay::AckDetails(modal) = state.overlay else {
        return Vec::new();
    };
    let post_id = modal.post_id;
    match (key.code, key.modifiers) {
        (KeyCode::Char('a'), KeyModifiers::NONE) => {
            if state
                .find_post_by_id(post_id)
                .is_some_and(|p| state.is_channel_previewed(p.channel_id))
                && guard_preview_mutation(state)
            {
                return Vec::new();
            }
            return acknowledge_post_by_id(state, post_id);
        }
        (KeyCode::PageUp, KeyModifiers::NONE) => {
            move_ack_details_selection(state, -ACK_MODAL_PAGE_STEP);
            return Vec::new();
        }
        (KeyCode::PageDown, KeyModifiers::NONE) => {
            move_ack_details_selection(state, ACK_MODAL_PAGE_STEP);
            return Vec::new();
        }
        _ => {}
    }
    match dispatch_list_modal_nav(&mut state.keymap.common.nav, key) {
        ListModalNav::Dismiss => state.dismiss_overlay(),
        ListModalNav::Move(delta) => move_ack_details_selection(state, delta),
        ListModalNav::First => {
            if let Overlay::AckDetails(m) = &mut state.overlay {
                m.selected = 0;
            }
        }
        ListModalNav::Last => {
            let len = state.sorted_acknowledgements_for_post(post_id).len();
            if let Overlay::AckDetails(m) = &mut state.overlay {
                m.selected = len.saturating_sub(1);
            }
        }
        ListModalNav::Confirm | ListModalNav::Unhandled => {}
    }
    Vec::new()
}

/// Moves the selection cursor inside `Overlay::AckDetails` by `delta`, clamped to list bounds.
pub(super) fn move_ack_details_selection(state: &mut AppState, delta: isize) {
    let Overlay::AckDetails(modal) = state.overlay else {
        return;
    };
    let len = state.sorted_acknowledgements_for_post(modal.post_id).len();
    if let Overlay::AckDetails(m) = &mut state.overlay {
        if len == 0 {
            m.selected = 0;
            return;
        }
        let max_idx = (len - 1).cast_signed();
        let next = (m.selected.cast_signed().saturating_add(delta)).clamp(0, max_idx);
        m.selected = usize::try_from(next).unwrap_or(0);
    }
}
