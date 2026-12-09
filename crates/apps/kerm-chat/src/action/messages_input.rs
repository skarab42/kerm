//! Message stream keyboard navigation, post actions (edit/delete/react), and pagination prefetch.

use crossterm::event::KeyCode;
use tracing::info;

use super::{
    Effect,
    composer_input::enter_edit_mode,
    media::{open_selected_media, preview_selected_media, save_selected_media},
    thread::open_selected_post_thread,
    workspace::maybe_emit_read_receipt,
};
use crate::state::{
    AppState, DeleteConfirmState, FocusPane, MAX_CHANNEL_POSTS_BUFFER, Overlay, PaginationState,
    ReactionPickerState,
};

/// Distance from the top of the rendered stream (in lines) at which older posts are pre-fetched.
const PREFETCH_THRESHOLD_LINES: u16 = 15;

pub(super) fn handle_messages_key(state: &mut AppState, code: KeyCode) -> Vec<Effect> {
    let max_scroll = state.last_max_scroll.get();
    let page_step = messages_page_step(state);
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
            state.scroll_from_bottom = state
                .scroll_from_bottom
                .saturating_add(page_step)
                .min(max_scroll);
            maybe_prefetch_older_posts(state)
        }
        KeyCode::PageDown => {
            state.scroll_from_bottom = state
                .scroll_from_bottom
                .min(max_scroll)
                .saturating_sub(page_step);
            maybe_emit_read_receipt(state)
        }
        KeyCode::End | KeyCode::Char('G') => {
            state.scroll_from_bottom = 0;
            state.selected_post_id = None;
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
        KeyCode::Char('e') => begin_edit_selected_post(state),
        KeyCode::Char('d') => open_delete_confirm_for_selected_post(state),
        KeyCode::Char('r') => open_reaction_picker_for_selected_post(state),
        _ => {}
    }
}

fn messages_page_step(state: &AppState) -> u16 {
    let stream_h = state.layout.get().messages_stream.height;
    if stream_h == 0 {
        10
    } else {
        stream_h.saturating_sub(2).max(1)
    }
}

fn open_reaction_picker_for_selected_post(state: &mut AppState) {
    if let Some(post_id) = state.selected_post_id {
        state.overlay = Overlay::ReactionPicker(ReactionPickerState {
            post_id,
            query: String::new(),
            selected: 0,
        });
        state.sync_composer_focus();
    }
}

fn begin_edit_selected_post(state: &mut AppState) {
    if state.selected_post_id.is_none() {
        return;
    }
    let Some(post) = state.selected_own_post() else {
        state.set_error(rust_i18n::t!("messages.edit_not_owner").into_owned());
        return;
    };
    let (id, ch_id, body) = (post.id, post.channel_id, post.message.clone());
    enter_edit_mode(state, id, ch_id, &body);
}

fn open_delete_confirm_for_selected_post(state: &mut AppState) {
    if state.selected_post_id.is_none() {
        return;
    }
    let Some(post) = state.selected_own_post() else {
        state.set_error(rust_i18n::t!("messages.delete_not_owner").into_owned());
        return;
    };
    let preview = crate::format::sanitize_terminal_text(&post.message);
    state.overlay = Overlay::DeleteConfirm(DeleteConfirmState {
        post_id: post.id,
        channel_id: post.channel_id,
        preview,
    });
    state.sync_composer_focus();
}

pub(super) fn maybe_prefetch_older_posts(state: &mut AppState) -> Vec<Effect> {
    if state.pagination != PaginationState::HasMore || state.posts.len() >= MAX_CHANNEL_POSTS_BUFFER
    {
        return Vec::new();
    }
    let distance_from_top = state
        .last_max_scroll
        .get()
        .saturating_sub(state.scroll_from_bottom);
    if distance_from_top > PREFETCH_THRESHOLD_LINES {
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
    state.pagination = PaginationState::Loading;
    state.posts_revision = state.posts_revision.wrapping_add(1);
    let request_id = state.next_older_posts_request_id();
    info!(
        before = %before,
        distance_from_top,
        buffered = state.posts.len(),
        "prefetching older posts"
    );

    vec![Effect::LoadOlderPosts {
        generation: state.workspace_generation,
        subdomain,
        channel_id,
        before,
        request_id,
    }]
}
