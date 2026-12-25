//! Channel Pinned Posts modal overlay (`/pins`, `/pinned`, `Alt+p`): open, async load/error
//! results, jump-to-post, unpin with rollback refresh, and keyboard/mouse navigation.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::models::{post::PostList, user::User};
use kerm_chat_core::lookup::ordered_pinned_posts;
use rust_i18n::t;
use uuid::Uuid;

use super::{
    Effect, PostEffect, QueryEffect,
    jump::jump_to_post,
    overlays::{ListModalNav, dispatch_list_modal_nav},
    params::{LoadPinnedPostsParams, SetPostPinnedParams},
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, FocusPane, Overlay, PinnedModalState},
};

/// Opens `Overlay::PinnedPosts` for the active channel (or open thread's parent channel when
/// invoked from a thread pane or thread composer).
pub(super) fn open_pinned_modal(
    state: &mut AppState,
    explicit_channel: Option<Uuid>,
) -> Vec<Effect> {
    let target_channel = explicit_channel.or_else(|| resolve_target_channel(state));
    let Some(channel_id) = target_channel else {
        state.set_info(t!("pinned.no_channel").into_owned());
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        state.set_info(t!("pinned.no_channel").into_owned());
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let generation = state.workspace_generation;
    let request_id = state.next_pinned_modal_request_id();
    let channel_label = sanitize_terminal_text(&state.channel_display_target(channel_id));

    state.open_overlay(Overlay::PinnedPosts(Box::new(PinnedModalState::loading(
        channel_id,
        channel_label,
        request_id,
    ))));
    vec![Effect::Query(QueryEffect::LoadPinnedPosts(
        LoadPinnedPostsParams {
            generation,
            request_id,
            subdomain,
            channel_id,
        },
    ))]
}

fn resolve_target_channel(state: &AppState) -> Option<Uuid> {
    if matches!(
        state.focus,
        FocusPane::ThreadMessages | FocusPane::ThreadComposer
    ) && let Some(thread) = state.thread.as_deref()
    {
        return Some(thread.session.channel_id);
    }
    state
        .active_channel_id
        .or_else(|| state.thread.as_deref().map(|t| t.session.channel_id))
}

/// Re-emits `LoadPinnedPosts` for the currently open `Overlay::PinnedPosts` (used on reconnect
/// resync and after a failed unpin rollback).
pub(super) fn reload_open_pinned_modal(state: &mut AppState) -> Vec<Effect> {
    let Some(subdomain) = state.active_server().map(|s| s.name.clone()) else {
        return Vec::new();
    };
    let generation = state.workspace_generation;
    let channel_id = match &state.overlay {
        Overlay::PinnedPosts(modal) => modal.channel_id,
        _ => return Vec::new(),
    };
    let request_id = state.next_pinned_modal_request_id();
    if let Overlay::PinnedPosts(modal) = &mut state.overlay {
        modal.request_id = request_id;
    }
    vec![Effect::Query(QueryEffect::LoadPinnedPosts(
        LoadPinnedPostsParams {
            generation,
            request_id,
            subdomain,
            channel_id,
        },
    ))]
}

/// Applies the async result of `GET /api/v4/channels/:channelId/pinned`.
pub(super) fn handle_pinned_loaded(
    state: &mut AppState,
    (generation, request_id): (u64, u64),
    channel_id: Uuid,
    posts: &PostList,
    users: Vec<User>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    state.insert_users(users);
    if let Overlay::PinnedPosts(modal) = &mut state.overlay
        && modal.request_id == request_id
        && modal.channel_id == channel_id
    {
        modal.loading = false;
        modal.posts = ordered_pinned_posts(posts);
        modal.error = None;
        modal.clamp_selected();
    }
    Vec::new()
}

/// Applies a failed `GET /api/v4/channels/:channelId/pinned` response.
pub(super) fn handle_pinned_failed(
    state: &mut AppState,
    (generation, request_id): (u64, u64),
    channel_id: Uuid,
    message: String,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if let Overlay::PinnedPosts(modal) = &mut state.overlay
        && modal.request_id == request_id
        && modal.channel_id == channel_id
    {
        modal.loading = false;
        modal.error = Some(message);
    }
    Vec::new()
}

/// Restores/refreshes an open `Overlay::PinnedPosts` when a pin/unpin mutation fails.
pub(super) fn handle_set_pinned_failed_in_modal(
    state: &mut AppState,
    post_id: Uuid,
    previous_pinned: bool,
) -> Vec<Effect> {
    let Overlay::PinnedPosts(modal) = &state.overlay else {
        return Vec::new();
    };
    let modal_channel = modal.channel_id;
    if previous_pinned
        && let Some(cached) = find_cached_post(state, modal_channel, post_id)
        && let Overlay::PinnedPosts(modal) = &mut state.overlay
    {
        modal.upsert_or_remove_from_edit(&cached);
    }
    reload_open_pinned_modal(state)
}

fn find_cached_post(
    state: &AppState,
    channel_id: Uuid,
    post_id: Uuid,
) -> Option<kerm_chat_api::models::post::Post> {
    state
        .stream
        .buffer
        .posts
        .iter()
        .chain(
            state
                .thread
                .as_deref()
                .map_or(&[][..], |t| t.stream.buffer.posts.as_slice()),
        )
        .find(|p| p.id == post_id && p.channel_id == channel_id)
        .cloned()
}

/// Handles keyboard input inside `Overlay::PinnedPosts`.
pub(super) fn handle_pinned_modal_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match (key.code, key.modifiers) {
        (KeyCode::Char('g'), KeyModifiers::NONE) => return jump_to_selected_pinned_post(state),
        (KeyCode::Char('P'), KeyModifiers::NONE | KeyModifiers::SHIFT)
        | (KeyCode::Char('d') | KeyCode::Delete, KeyModifiers::NONE) => {
            return unpin_selected_pinned_post(state);
        }
        _ => {}
    }
    match dispatch_list_modal_nav(&mut state.keymap.common.nav, key) {
        ListModalNav::Dismiss => state.dismiss_overlay(),
        ListModalNav::Move(delta) => {
            if let Overlay::PinnedPosts(modal) = &mut state.overlay
                && !modal.loading
            {
                modal.move_selection(delta);
            }
        }
        ListModalNav::First => {
            if let Overlay::PinnedPosts(modal) = &mut state.overlay {
                modal.select_first();
            }
        }
        ListModalNav::Last => {
            if let Overlay::PinnedPosts(modal) = &mut state.overlay {
                modal.select_last();
            }
        }
        ListModalNav::Confirm => return jump_to_selected_pinned_post(state),
        ListModalNav::Unhandled => {}
    }
    Vec::new()
}

/// Jumps to the currently highlighted pinned post, closing the modal first.
pub(super) fn jump_to_selected_pinned_post(state: &mut AppState) -> Vec<Effect> {
    let target = match &state.overlay {
        Overlay::PinnedPosts(modal) => {
            if modal.loading {
                return Vec::new();
            }
            let Some(post) = modal.selected_post() else {
                return Vec::new();
            };
            (post.channel_id, post.id, post.root_id)
        }
        _ => return Vec::new(),
    };
    state.dismiss_overlay();
    jump_to_post(state, target.0, target.1, target.2)
}

/// Optimistically unpins the currently highlighted post from the modal and channel/thread buffers.
pub(super) fn unpin_selected_pinned_post(state: &mut AppState) -> Vec<Effect> {
    if matches!(&state.overlay, Overlay::PinnedPosts(modal) if state.is_channel_previewed(modal.channel_id))
        && super::channel_preview::guard_preview_mutation(state)
    {
        return Vec::new();
    }
    let Some(subdomain) = state.active_server().map(|s| s.name.clone()) else {
        return Vec::new();
    };
    let generation = state.workspace_generation;
    let post_id = match &mut state.overlay {
        Overlay::PinnedPosts(modal) if !modal.loading => {
            let Some(post) = modal.selected_post() else {
                return Vec::new();
            };
            let id = post.id;
            modal.posts.retain(|p| p.id != id);
            modal.clamp_selected();
            modal.error = None;
            id
        }
        _ => return Vec::new(),
    };

    let request_id = state.pin_requests.start(post_id, true);
    state.set_post_pinned_local(post_id, false);
    state.set_info(t!("messages.post_unpinned").into_owned());
    vec![Effect::Post(PostEffect::SetPostPinned(
        SetPostPinnedParams {
            generation,
            request_id,
            subdomain,
            post_id,
            pinned: false,
        },
    ))]
}
