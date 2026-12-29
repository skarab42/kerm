//! Move Thread modal (`W` on a selected message or thread post): eligibility, input, and reduction.

use kerm_chat_api::{
    PostPageCursor,
    models::{channel::ChannelType, post::Post},
};
use kerm_chat_core::move_thread::{
    MoveThreadBlockReason, MoveThreadEligibility, check_move_thread_eligibility,
    filtered_move_thread_targets,
};
use kerm_tui::event::KeyEvent;
use rust_i18n::t;
use uuid::Uuid;

use super::{
    Effect, PostAction, PostEffect, QueryEffect,
    forward_modal::build_preview_text,
    overlays::{PagedPickerOutcome, dispatch_paged_filterable_picker_key, step_picker_selection},
    params::{MoveThreadParams, PostLoadParams},
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ChannelEntry, MainView, MoveThreadModalState, Overlay},
};

/// Opens `Overlay::MoveThread` for the selected post in the channel or thread stream, or shows a
/// localized info banner if the thread is ineligible to be moved.
pub(super) fn open_move_thread_modal_for_selected_post(state: &mut AppState, in_thread: bool) {
    let Some(post) = state.selected_raw_post(in_thread) else {
        return;
    };
    let source_channel = state.channel_or_preview(post.channel_id);
    match check_move_thread_eligibility(post, source_channel) {
        MoveThreadEligibility::Blocked(reason) => {
            let msg = match reason {
                MoveThreadBlockReason::EphemeralPost => state.ephemeral_action_unsupported_notice(),
                MoveThreadBlockReason::SystemPost => t!("move_thread.blocked_system").into_owned(),
                MoveThreadBlockReason::DeletedPost => {
                    t!("move_thread.blocked_deleted").into_owned()
                }
                MoveThreadBlockReason::DirectOrGroupChannel => {
                    t!("move_thread.blocked_dm_gm").into_owned()
                }
                MoveThreadBlockReason::ArchivedChannel => {
                    t!("move_thread.blocked_archived").into_owned()
                }
                MoveThreadBlockReason::ChannelUnavailable => {
                    t!("move_thread.blocked_unavailable").into_owned()
                }
            };
            state.set_info(msg);
        }
        MoveThreadEligibility::Allowed {
            root_post_id,
            source_channel_id,
            source_channel_name,
        } => {
            let source_is_private =
                source_channel.is_some_and(|ch| ch.kind == ChannelType::Private);
            let clean_name = sanitize_terminal_text(&source_channel_name);
            let source_channel_label = if source_is_private {
                format!("🔒 {clean_name}")
            } else {
                format!("#{clean_name}")
            };
            let preview_post = find_root_post(state, root_post_id).unwrap_or(post);
            let preview_body = build_preview_text(preview_post);
            let request_id = state.next_move_thread_request_id();
            let modal = MoveThreadModalState::open(
                request_id,
                root_post_id,
                source_channel_id,
                source_channel_label,
                preview_body,
            );
            state.open_overlay(Overlay::MoveThread(Box::new(modal)));
        }
    }
}

fn find_root_post(state: &AppState, root_post_id: Uuid) -> Option<&Post> {
    if let Some(thread) = state.thread.as_deref()
        && let Some(post) = thread
            .stream
            .buffer
            .posts
            .iter()
            .find(|p| p.id == root_post_id)
    {
        return Some(post);
    }
    state
        .stream
        .buffer
        .posts
        .iter()
        .find(|p| p.id == root_post_id)
}

/// Handles keyboard input inside `Overlay::MoveThread`.
pub(super) fn handle_move_thread_modal_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let outcome = {
        let Overlay::MoveThread(modal) = &mut state.overlay else {
            return Vec::new();
        };
        if modal.submitting {
            return Vec::new();
        }
        dispatch_paged_filterable_picker_key(&mut state.keymap.common, &mut modal.query, key)
    };
    match outcome {
        PagedPickerOutcome::Cancel => state.dismiss_overlay(),
        PagedPickerOutcome::Confirm => return submit_move_thread(state),
        PagedPickerOutcome::Move(delta) => move_move_thread_modal_target(state, delta),
        PagedPickerOutcome::Page(dir) => step_move_thread_clamped(state, dir, false),
        PagedPickerOutcome::HalfPage(dir) => step_move_thread_clamped(state, dir, true),
        PagedPickerOutcome::JumpTop | PagedPickerOutcome::QueryChanged => {
            if let Overlay::MoveThread(modal) = &mut state.overlay {
                modal.selected = 0;
                modal.error = None;
            }
        }
        PagedPickerOutcome::JumpBottom => {
            let last = move_thread_modal_target_len(state).saturating_sub(1);
            if let Overlay::MoveThread(modal) = &mut state.overlay {
                modal.selected = last;
                modal.error = None;
            }
        }
        PagedPickerOutcome::Handled => {}
    }
    Vec::new()
}

fn step_move_thread_clamped(state: &mut AppState, dir: isize, half: bool) {
    let len = move_thread_modal_target_len(state);
    if len == 0 {
        return;
    }
    let page = usize::from(state.layout.get().overlay_list.height).max(5);
    let step = if half { (page / 2).max(1) } else { page };
    if let Overlay::MoveThread(modal) = &mut state.overlay {
        modal.selected = if dir < 0 {
            modal.selected.saturating_sub(step)
        } else {
            modal.selected.saturating_add(step).min(len - 1)
        };
        modal.error = None;
    }
}

/// Handles bracketed paste while `Overlay::MoveThread` is open.
pub(super) fn paste_move_thread_modal_input(state: &mut AppState, text: &str) {
    let Overlay::MoveThread(modal) = &mut state.overlay else {
        return;
    };
    if modal.submitting {
        return;
    }
    kerm_tui::apply_line_paste(&mut modal.query, text, true);
    modal.selected = 0;
    modal.error = None;
}

/// Returns the number of matching destination channels for the active `MoveThread` modal.
pub(super) fn move_thread_modal_target_len(state: &AppState) -> usize {
    let Overlay::MoveThread(modal) = &state.overlay else {
        return 0;
    };
    filtered_move_thread_targets(
        modal.source_channel_id,
        &state.channel_entries,
        &modal.query,
    )
    .len()
}

/// Moves the highlighted destination row in `Overlay::MoveThread` by `delta` with wrapping.
pub(super) fn move_move_thread_modal_target(state: &mut AppState, delta: isize) {
    let len = move_thread_modal_target_len(state);
    step_picker_selection(state, delta, len);
}

/// Selects and submits destination row `idx` in `Overlay::MoveThread` (used by mouse click).
pub(super) fn click_move_thread_modal_target(state: &mut AppState, idx: usize) -> Vec<Effect> {
    let len = move_thread_modal_target_len(state);
    if let Overlay::MoveThread(modal) = &mut state.overlay
        && !modal.submitting
        && idx < len
    {
        modal.selected = idx;
        modal.error = None;
        return submit_move_thread(state);
    }
    Vec::new()
}

/// Validates and dispatches `PostEffect::MoveThread` for the active modal.
pub(super) fn submit_move_thread(state: &mut AppState) -> Vec<Effect> {
    let Overlay::MoveThread(modal) = &state.overlay else {
        return Vec::new();
    };
    if modal.submitting {
        return Vec::new();
    }
    let targets = filtered_move_thread_targets(
        modal.source_channel_id,
        &state.channel_entries,
        &modal.query,
    );
    let Some(entry) = targets.get(modal.selected.min(targets.len().saturating_sub(1))) else {
        if let Overlay::MoveThread(modal) = &mut state.overlay {
            modal.error = Some(t!("move_thread.no_target").into_owned());
        }
        return Vec::new();
    };
    let target_channel_id = entry.channel.id;
    let target_label = format_target_label(state, entry);
    let request_id = modal.request_id;
    let root_post_id = modal.root_post_id;
    let source_channel_id = modal.source_channel_id;
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let generation = state.workspace_generation;

    if let Overlay::MoveThread(modal) = &mut state.overlay {
        modal.submitting = true;
        modal.error = None;
    }
    vec![Effect::Post(PostEffect::MoveThread(MoveThreadParams {
        generation,
        request_id,
        subdomain,
        root_post_id,
        source_channel_id,
        target_channel_id,
        target_label,
    }))]
}

fn format_target_label(state: &AppState, entry: &ChannelEntry) -> String {
    let label = sanitize_terminal_text(&state.format_channel_label(entry));
    match entry.channel.kind {
        ChannelType::Private => format!("🔒 {label}"),
        _ => format!("#{label}"),
    }
}

/// Reduces `PostAction::ThreadMoved` and `PostAction::MoveThreadFailed` results.
pub(super) fn reduce_move_thread_action(state: &mut AppState, action: PostAction) -> Vec<Effect> {
    match action {
        PostAction::ThreadMoved {
            generation,
            request_id,
            root_post_id,
            source_channel_id,
            target_channel_id,
            target_label,
        } if generation == state.workspace_generation => apply_thread_moved(
            state,
            (generation, request_id),
            (root_post_id, source_channel_id, target_channel_id),
            &target_label,
        ),
        PostAction::MoveThreadFailed {
            generation,
            request_id,
            message,
        } if generation == state.workspace_generation => {
            match &mut state.overlay {
                Overlay::MoveThread(m) if m.request_id == request_id => {
                    m.submitting = false;
                    m.error = Some(message);
                }
                _ => state.set_error(message),
            }
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn apply_thread_moved(
    state: &mut AppState,
    (generation, request_id): (u64, u64),
    (root_post_id, source_channel_id, target_channel_id): (Uuid, Uuid, Uuid),
    target_label: &str,
) -> Vec<Effect> {
    if matches!(&state.overlay, Overlay::MoveThread(modal) if modal.request_id == request_id) {
        state.dismiss_overlay();
    }
    if state
        .thread
        .as_deref()
        .is_some_and(|thread| thread.session.root_post_id == root_post_id)
    {
        state.close_thread();
    }
    if state.is_channel_visible(source_channel_id) {
        state.remove_post_by_id(root_post_id);
    }

    let mut effects = Vec::new();
    if let Some(server) = state.active_server() {
        let subdomain = server.name.clone();
        let team_id = server.effective_team_id();
        if !state.is_previewing_channel()
            && let Some(active_id) = state.active_channel_id
            && (active_id == source_channel_id || active_id == target_channel_id)
        {
            let posts_request_id = state.next_posts_request_id();
            effects.push(Effect::Query(QueryEffect::LoadChannelPosts(
                PostLoadParams {
                    generation,
                    subdomain: subdomain.clone(),
                    channel_id: active_id,
                    cursor: PostPageCursor::Latest,
                    request_id: posts_request_id,
                    reset_scroll: false,
                },
            )));
        }
        effects.push(Effect::Query(QueryEffect::RefreshChannels {
            generation,
            subdomain,
            team_id,
        }));
    }
    if state.main_view == MainView::Threads {
        effects.extend(super::threads_view::refresh_threads_view(state));
    }
    state.set_info(t!("move_thread.moved_toast", target = target_label).into_owned());
    effects
}
