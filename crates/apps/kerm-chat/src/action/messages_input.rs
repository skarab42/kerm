//! Message stream keyboard navigation, post actions (edit/delete/react), and pagination prefetch.

use crossterm::event::KeyCode;
use tracing::info;

use super::{
    Effect, OlderPostsParams, QueryEffect,
    composer_input::enter_edit_mode,
    media::{open_selected_media, preview_selected_media, save_selected_media},
    thread::open_selected_post_thread,
    workspace::maybe_emit_read_receipt,
};
use crate::state::{
    AppState, DeleteConfirmState, FocusPane, MAX_CHANNEL_POSTS_BUFFER, MessageStreamState, Overlay,
    PaginationState, ReactionPickerState,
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
            maybe_emit_read_receipt(state)
        }
        KeyCode::PageUp => {
            state.stream.scroll_up(page_step);
            maybe_prefetch_older_posts(state)
        }
        KeyCode::PageDown => {
            state.stream.scroll_down(page_step);
            maybe_emit_read_receipt(state)
        }
        KeyCode::End | KeyCode::Char('G') => {
            state.stream.scroll_to_bottom();
            maybe_emit_read_receipt(state)
        }
        KeyCode::Enter | KeyCode::Char('t') => open_selected_post_thread(state),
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
        KeyCode::Char('e') => begin_edit_selected_post(state, false),
        KeyCode::Char('d') => open_delete_confirm_for_selected_post(state, false),
        KeyCode::Char('r') => open_reaction_picker_for_selected_post(state, false),
        _ => {}
    }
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
pub(super) fn begin_edit_selected_post(state: &mut AppState, in_thread: bool) {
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
        state.set_error(rust_i18n::t!("messages.edit_not_owner").into_owned());
        return;
    };
    let (id, ch_id, body) = (post.id, post.channel_id, post.message.clone());
    enter_edit_mode(state, id, ch_id, &body, in_thread);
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
