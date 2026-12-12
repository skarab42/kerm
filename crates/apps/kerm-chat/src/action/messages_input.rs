//! Message stream keyboard navigation, post actions (edit/delete/react), and pagination prefetch.

use crossterm::event::KeyCode;
use kerm_chat_api::PostPageCursor;
use tracing::info;
use uuid::Uuid;

use super::{
    Effect, MediaEffect, NewerPostsParams, OlderPostsParams, PostLoadParams, QueryEffect,
    composer_input::enter_edit_mode,
    jump::jump_to_selected_permalink,
    media::{open_selected_media, preview_selected_media, save_selected_media},
    search::toggle_bookmark_selected_post,
    thread::open_selected_post_thread,
    workspace::maybe_emit_read_receipt,
};
use crate::state::{
    AppState, DeleteConfirmState, FocusPane, LoadStatus, MAX_CHANNEL_POSTS_BUFFER,
    MessageStreamState, Overlay, PaginationState, ReactionPickerState,
};

pub(super) fn handle_messages_key(state: &mut AppState, code: KeyCode) -> Vec<Effect> {
    let page_step = MessageStreamState::page_step(state.layout.get().messages_stream.height);
    match code {
        KeyCode::Up | KeyCode::Char('k') => {
            state.move_selected_post(-1);
            state.ensure_selected_post_visible();
            maybe_prefetch_older_posts(state)
        }
        KeyCode::Down | KeyCode::Char('j') => {
            state.move_selected_post(1);
            state.ensure_selected_post_visible();
            after_scroll_down(state)
        }
        KeyCode::PageUp => {
            state.stream.scroll_up(page_step);
            maybe_prefetch_older_posts(state)
        }
        KeyCode::PageDown => {
            state.stream.scroll_down(page_step);
            after_scroll_down(state)
        }
        KeyCode::End | KeyCode::Char('G') => jump_to_live_bottom(state),
        KeyCode::Enter | KeyCode::Char('t') => open_selected_post_thread(state),
        KeyCode::Char('e') => begin_edit_selected_post(state, false),
        KeyCode::Char('g') => jump_to_selected_permalink(state, false),
        KeyCode::Char('y') => copy_selected_post_text(state, false),
        KeyCode::Char('b') => toggle_bookmark_selected_post(state, false),
        KeyCode::Char('v') => preview_selected_media(state, false),
        KeyCode::Char('o') => open_selected_media(state, false),
        KeyCode::Char('s') => save_selected_media(state, false),
        other => {
            handle_messages_local_key(state, other);
            Vec::new()
        }
    }
}

fn handle_messages_local_key(state: &mut AppState, code: KeyCode) {
    match code {
        KeyCode::Left | KeyCode::Char('h') => {
            state.focus = FocusPane::Sidebar;
            state.sync_composer_focus();
        }
        KeyCode::Right | KeyCode::Char('l') if state.thread.is_some() => {
            state.focus = FocusPane::ThreadMessages;
            state.sync_composer_focus();
        }
        KeyCode::Char('d') => open_delete_confirm_for_selected_post(state, false),
        KeyCode::Char('r') => open_reaction_picker_for_selected_post(state, false),
        _ => {}
    }
}

/// Copies the selected post's message text (falling back to webhook attachment summary) to clipboard.
pub(super) fn copy_selected_post_text(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some(post) = state.selected_post(in_thread) else {
        return Vec::new();
    };
    let text = if post.message.trim().is_empty() {
        post.attachment_summary().unwrap_or_default()
    } else {
        post.message.clone()
    };
    if text.trim().is_empty() {
        state.set_info(rust_i18n::t!("messages.copy_empty").into_owned());
        return Vec::new();
    }
    vec![Effect::Media(MediaEffect::CopyToClipboard(text))]
}

/// Opens the reaction picker modal for the selected post in the channel or thread stream.
pub(super) fn open_reaction_picker_for_selected_post(state: &mut AppState, in_thread: bool) {
    if let Some(post_id) = state.stream_ref(in_thread).and_then(|s| s.selected_post_id) {
        state.open_overlay(Overlay::ReactionPicker(ReactionPickerState {
            post_id,
            query: String::new(),
            selected: 0,
        }));
    }
}

/// Enters edit mode for the selected post in the channel or thread stream if owned by `me`.
pub(super) fn begin_edit_selected_post(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some(stream) = state.stream_ref(in_thread) else {
        return Vec::new();
    };
    if stream.selected_post_id.is_none() {
        return Vec::new();
    }
    let Some(post) = state
        .me
        .as_ref()
        .and_then(|me| stream.selected_own_post(me.id))
    else {
        state.set_error(rust_i18n::t!("messages.edit_not_owner").into_owned());
        return Vec::new();
    };
    let (id, ch_id, body) = (post.id, post.channel_id, post.message.clone());
    enter_edit_mode(state, id, ch_id, &body, in_thread)
}

/// Opens the delete confirmation modal for the selected post if owned by `me`.
pub(super) fn open_delete_confirm_for_selected_post(state: &mut AppState, in_thread: bool) {
    let Some(stream) = state.stream_ref(in_thread) else {
        return;
    };
    if stream.selected_post_id.is_none() {
        return;
    }
    let Some(post) = state
        .me
        .as_ref()
        .and_then(|me| stream.selected_own_post(me.id))
    else {
        state.set_error(rust_i18n::t!("messages.delete_not_owner").into_owned());
        return;
    };
    let raw_preview = if post.message.trim().is_empty() {
        post.attachment_summary().unwrap_or_default()
    } else {
        post.message.clone()
    };
    let preview = crate::format::sanitize_terminal_text(&raw_preview);
    state.open_overlay(Overlay::DeleteConfirm(DeleteConfirmState {
        post_id: post.id,
        channel_id: post.channel_id,
        preview,
    }));
}

pub(super) fn maybe_prefetch_older_posts(state: &mut AppState) -> Vec<Effect> {
    if state.stream.posts.len() >= MAX_CHANNEL_POSTS_BUFFER
        || !state.stream.should_prefetch_older(state.pagination)
    {
        return Vec::new();
    }
    let (Some(before), Some(channel_id), Some(server)) = (
        state.oldest_post_id,
        state.active_channel_id,
        state.active_server(),
    ) else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let distance_from_top = state.stream.distance_from_top();
    state.pagination = PaginationState::Loading;
    state.stream.bump_revision();
    let request_id = state.next_older_posts_request_id();
    info!(
        before = %before,
        distance_from_top,
        buffered = state.stream.posts.len(),
        "prefetching older posts"
    );

    vec![Effect::Query(QueryEffect::LoadOlderPosts(
        OlderPostsParams {
            generation: state.workspace_generation,
            subdomain,
            channel_id,
            before,
            request_id,
        },
    ))]
}

/// Prefetches newer posts when scrolling down in a detached `around` window, or emits a read receipt.
pub(super) fn after_scroll_down(state: &mut AppState) -> Vec<Effect> {
    if state.is_detached_from_live_tail() {
        maybe_prefetch_newer_posts(state)
    } else {
        maybe_emit_read_receipt(state)
    }
}

pub(super) fn maybe_prefetch_newer_posts(state: &mut AppState) -> Vec<Effect> {
    if !state.stream.should_prefetch_newer(state.newer_pagination) {
        return Vec::new();
    }
    let (Some(after), Some(channel_id), Some(server)) = (
        state.newest_post_id,
        state.active_channel_id,
        state.active_server(),
    ) else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    state.newer_pagination = PaginationState::Loading;
    state.stream.bump_revision();
    let request_id = state.next_newer_posts_request_id();
    info!(
        after = %after,
        scroll_from_bottom = state.stream.scroll_from_bottom.get(),
        buffered = state.stream.posts.len(),
        "prefetching newer posts"
    );

    vec![Effect::Query(QueryEffect::LoadNewerPosts(
        NewerPostsParams {
            generation: state.workspace_generation,
            subdomain,
            channel_id,
            after,
            request_id,
        },
    ))]
}

pub(super) fn jump_to_live_bottom(state: &mut AppState) -> Vec<Effect> {
    if !state.is_detached_from_live_tail() {
        state.stream.scroll_to_bottom();
        return maybe_emit_read_receipt(state);
    }
    let (Some(channel_id), Some(server)) = (state.active_channel_id, state.active_server()) else {
        state.stream.scroll_to_bottom();
        return Vec::new();
    };
    let subdomain = server.name.clone();
    state.stream.reset();
    state.oldest_post_id = None;
    state.newest_post_id = None;
    state.pagination = PaginationState::Exhausted;
    state.newer_pagination = PaginationState::Exhausted;
    state.pending_jump_post_id = None;
    state.next_older_posts_request_id();
    state.next_newer_posts_request_id();
    state.load_status = LoadStatus::LoadingMessages;
    let request_id = state.next_posts_request_id();

    vec![Effect::Query(QueryEffect::LoadChannelPosts(
        PostLoadParams {
            generation: state.workspace_generation,
            subdomain,
            channel_id,
            cursor: PostPageCursor::Latest,
            request_id,
            reset_scroll: true,
        },
    ))]
}

pub(super) fn handle_paged_posts_failed(
    state: &mut AppState,
    channel_id: Uuid,
    request_id: u64,
    message: String,
    is_newer: bool,
) -> Vec<Effect> {
    let expected = if is_newer {
        state.newer_posts_request_id
    } else {
        state.older_posts_request_id
    };
    if state.active_channel_id == Some(channel_id) && expected == request_id {
        if is_newer {
            state.newer_pagination = PaginationState::HasMore;
        } else {
            state.pagination = PaginationState::HasMore;
        }
        state.stream.bump_revision();
        state.set_error(message);
    }
    Vec::new()
}
