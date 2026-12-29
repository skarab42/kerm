//! Post Edit History modal (`E`): eligibility check, keyboard/mouse navigation,
//! Diff/Full preview toggle, inline restore confirmation, and async result reduction.

use kerm_chat_api::models::post::Post;
use kerm_chat_core::edit_history::{
    EditHistoryBlockReason, EditHistoryEligibility, PostRevision, can_restore_revision,
    check_edit_history_eligibility,
};
use kerm_tui::{
    CommonModalAction, CommonNavAction, DispatchOutcome,
    event::{KeyCode, KeyEvent, Modifiers},
};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    Effect, PostAction, PostEffect, QueryEffect,
    params::{LoadPostEditHistoryParams, RestorePostVersionParams},
};
use crate::state::{AppState, EditHistoryModalState, Overlay};

/// Opens `Overlay::EditHistory` for the selected post in the channel or thread stream,
/// or displays a localized info notice when the post has no inspectable edit history.
pub(super) fn open_edit_history_for_selected_post(
    state: &mut AppState,
    in_thread: bool,
) -> Vec<Effect> {
    let Some(post) = state.selected_raw_post(in_thread).cloned() else {
        return Vec::new();
    };
    let (post_id, channel_id) = match check_edit_history_eligibility(&post) {
        EditHistoryEligibility::Allowed {
            post_id,
            channel_id,
        } => (post_id, channel_id),
        EditHistoryEligibility::Blocked(reason) => {
            let key = match reason {
                EditHistoryBlockReason::EphemeralPost => "edit_history.blocked_ephemeral",
                EditHistoryBlockReason::SystemPost => "edit_history.blocked_system",
                EditHistoryBlockReason::DeletedPost => "edit_history.blocked_deleted",
                EditHistoryBlockReason::NotEdited => "edit_history.blocked_not_edited",
            };
            state.set_info(t!(key).into_owned());
            return Vec::new();
        }
    };
    let Some(subdomain) = state.active_server().map(|s| s.name.clone()) else {
        state.set_info(t!("edit_history.blocked_unavailable").into_owned());
        return Vec::new();
    };
    let generation = state.workspace_generation;
    let request_id = state.next_edit_history_request_id();
    state.open_overlay(Overlay::EditHistory(Box::new(
        EditHistoryModalState::loading(request_id, post_id, channel_id),
    )));
    vec![Effect::Query(QueryEffect::LoadPostEditHistory(
        LoadPostEditHistoryParams {
            generation,
            request_id,
            subdomain,
            post_id,
        },
    ))]
}

/// Returns `true` when the currently selected revision in `modal` may be restored.
#[must_use]
pub(crate) fn can_restore_selected_revision(
    state: &AppState,
    modal: &EditHistoryModalState,
) -> bool {
    if modal.is_busy() {
        return false;
    }
    let Some(rev) = modal.selected_revision() else {
        return false;
    };
    let channel = state.channel_or_preview(modal.channel_id);
    let is_preview = state.is_channel_previewed(modal.channel_id);
    can_restore_revision(rev, channel, is_preview)
}

/// Handles keyboard input inside `Overlay::EditHistory`.
pub(super) fn handle_edit_history_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let (restoring, confirming) = match &state.overlay {
        Overlay::EditHistory(modal) => (modal.restoring, modal.confirming_restore),
        _ => return Vec::new(),
    };
    if restoring {
        if is_dismiss_key(key) {
            state.dismiss_overlay();
        }
        return Vec::new();
    }
    if confirming {
        return handle_confirm_restore_key(state, key);
    }
    handle_browse_key(state, key)
}

fn is_dismiss_key(key: KeyEvent) -> bool {
    matches!(key.code, KeyCode::Escape) && key.modifiers == Modifiers::NONE
}

fn handle_confirm_restore_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if is_dismiss_key(key) {
        cancel_restore_confirm(state);
        return Vec::new();
    }
    if let DispatchOutcome::Matched(modal_act) = state.keymap.common.modal.dispatch(key) {
        return match modal_act {
            CommonModalAction::ConfirmYes => submit_restore_version(state),
            CommonModalAction::ConfirmNo => {
                cancel_restore_confirm(state);
                Vec::new()
            }
            _ => Vec::new(),
        };
    }
    match state.keymap.common.nav.dispatch(key) {
        DispatchOutcome::Matched(CommonNavAction::Confirm) => submit_restore_version(state),
        DispatchOutcome::Matched(CommonNavAction::Cancel) => {
            cancel_restore_confirm(state);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn cancel_restore_confirm(state: &mut AppState) {
    if let Overlay::EditHistory(modal) = &mut state.overlay {
        modal.confirming_restore = false;
    }
}

fn handle_browse_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if is_dismiss_key(key) {
        state.dismiss_overlay();
        return Vec::new();
    }
    match (key.code, key.modifiers) {
        (KeyCode::Char('d' | 'D'), Modifiers::NONE | Modifiers::SHIFT) => {
            if let Overlay::EditHistory(modal) = &mut state.overlay {
                modal.toggle_preview_mode();
            }
            return Vec::new();
        }
        (KeyCode::Char('r' | 'R'), Modifiers::NONE | Modifiers::SHIFT) => {
            begin_restore_confirm(state);
            return Vec::new();
        }
        _ => {}
    }
    if let DispatchOutcome::Matched(nav) = state.keymap.common.nav.dispatch(key) {
        dispatch_browse_nav(state, nav);
    }
    Vec::new()
}

fn dispatch_browse_nav(state: &mut AppState, nav: CommonNavAction) {
    let regions = state.layout.get();
    let max_scroll = usize::from(regions.overlay_max_scroll);
    let page = usize::from(regions.overlay_preview.height.saturating_sub(2)).max(1);
    let step_page = isize::try_from(page).unwrap_or(isize::MAX);
    let step_half = isize::try_from((page / 2).max(1)).unwrap_or(isize::MAX);

    match nav {
        CommonNavAction::Cancel => state.dismiss_overlay(),
        CommonNavAction::MoveUp => update_edit_history_if_ready(state, |m| m.move_selection(-1)),
        CommonNavAction::MoveDown => update_edit_history_if_ready(state, |m| m.move_selection(1)),
        CommonNavAction::JumpTop => {
            update_edit_history_if_ready(state, EditHistoryModalState::select_first);
        }
        CommonNavAction::JumpBottom => {
            update_edit_history_if_ready(state, EditHistoryModalState::select_last);
        }
        CommonNavAction::PageUp => scroll_edit_history_preview(state, -step_page, max_scroll),
        CommonNavAction::PageDown => scroll_edit_history_preview(state, step_page, max_scroll),
        CommonNavAction::HalfPageUp => scroll_edit_history_preview(state, -step_half, max_scroll),
        CommonNavAction::HalfPageDown => scroll_edit_history_preview(state, step_half, max_scroll),
        CommonNavAction::Confirm => begin_restore_confirm(state),
        CommonNavAction::MoveLeft | CommonNavAction::MoveRight => {}
    }
}

fn begin_restore_confirm(state: &mut AppState) {
    let can_restore = match &state.overlay {
        Overlay::EditHistory(modal) => can_restore_selected_revision(state, modal),
        _ => false,
    };
    if can_restore && let Overlay::EditHistory(modal) = &mut state.overlay {
        modal.confirming_restore = true;
        modal.error = None;
    }
}

fn submit_restore_version(state: &mut AppState) -> Vec<Effect> {
    let Some(subdomain) = state.active_server().map(|s| s.name.clone()) else {
        return Vec::new();
    };
    let generation = state.workspace_generation;
    let Overlay::EditHistory(modal) = &mut state.overlay else {
        return Vec::new();
    };
    let Some(rev) = modal.selected_revision() else {
        modal.confirming_restore = false;
        return Vec::new();
    };
    let (request_id, post_id, version_id, version_number) =
        (modal.request_id, modal.post_id, rev.id, rev.version_number);
    modal.confirming_restore = false;
    modal.restoring = true;
    modal.error = None;
    vec![Effect::Post(PostEffect::RestorePostVersion(
        RestorePostVersionParams {
            generation,
            request_id,
            subdomain,
            post_id,
            version_id,
            version_number,
        },
    ))]
}

/// Applies `mutate` to `Overlay::EditHistory` when neither loading nor restoring.
pub(super) fn update_edit_history_if_ready(
    state: &mut AppState,
    mutate: impl FnOnce(&mut EditHistoryModalState),
) {
    if let Overlay::EditHistory(modal) = &mut state.overlay
        && !modal.is_busy()
    {
        mutate(modal);
    }
}

/// Scrolls the preview pane in `Overlay::EditHistory` by `delta` lines.
pub(super) fn scroll_edit_history_preview(state: &mut AppState, delta: isize, max_scroll: usize) {
    if let Overlay::EditHistory(modal) = &mut state.overlay
        && !modal.loading
    {
        modal.scroll_preview(delta, max_scroll);
    }
}

/// Reduces asynchronous Edit History load and version restore results.
pub(super) fn reduce_edit_history_action(state: &mut AppState, action: PostAction) -> Vec<Effect> {
    match action {
        PostAction::EditHistoryLoaded {
            generation,
            request_id,
            post_id,
            result,
        } => apply_edit_history_loaded(state, (generation, request_id), post_id, result),
        PostAction::VersionRestored {
            generation,
            request_id,
            post_id,
            version_number,
            result,
        } => apply_version_restored(
            state,
            (generation, request_id),
            (post_id, version_number),
            result,
        ),
        _ => {}
    }
    Vec::new()
}

fn apply_edit_history_loaded(
    state: &mut AppState,
    (generation, request_id): (u64, u64),
    post_id: Uuid,
    result: Result<Vec<PostRevision>, String>,
) {
    if generation != state.workspace_generation {
        return;
    }
    if let Overlay::EditHistory(modal) = &mut state.overlay
        && modal.request_id == request_id
        && modal.post_id == post_id
    {
        modal.loading = false;
        match result {
            Ok(revisions) => {
                modal.revisions = revisions;
                modal.selected = 0;
                modal.preview_scroll = 0;
                modal.error = None;
            }
            Err(message) => modal.error = Some(message),
        }
    }
}

fn apply_version_restored(
    state: &mut AppState,
    (generation, request_id): (u64, u64),
    (post_id, version_number): (Uuid, usize),
    result: Result<Box<Post>, String>,
) {
    if generation != state.workspace_generation {
        return;
    }
    match result {
        Ok(updated_post) => {
            state.apply_realtime_post_edit(&updated_post);
            if let Overlay::PinnedPosts(modal) = &mut state.overlay {
                modal.upsert_or_remove_from_edit(&updated_post);
            }
            if matches!(
                &state.overlay,
                Overlay::EditHistory(modal)
                    if modal.request_id == request_id && modal.post_id == post_id
            ) {
                state.dismiss_overlay();
            }
            state
                .set_info(t!("edit_history.restored_toast", version = version_number).into_owned());
        }
        Err(message) => {
            if let Overlay::EditHistory(modal) = &mut state.overlay
                && modal.request_id == request_id
                && modal.post_id == post_id
            {
                modal.restoring = false;
                modal.error = Some(message);
            } else {
                state.set_error(message);
            }
        }
    }
}
