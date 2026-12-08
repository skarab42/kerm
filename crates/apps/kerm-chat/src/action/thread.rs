//! Thread panel actions: opening threads, reading/selecting replies, and edit/delete/react/reply.

use crossterm::event::{KeyCode, KeyEvent};
use kerm_chat_api::models::post::Post;
use uuid::Uuid;

use super::{
    Effect,
    media::{open_selected_media, preview_selected_media, save_selected_media},
};
use crate::state::{
    AppState, DeleteConfirmState, EditingPost, FocusPane, LoadedThreadPage, Overlay,
    PaginationState, ReactionPickerState,
};

/// Opens the thread for the currently selected post in `Messages` and focuses `ThreadComposer`.
pub(super) fn open_selected_post_thread(state: &mut AppState) -> Vec<Effect> {
    let Some(channel_id) = state.active_channel_id else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let Some(post) = state
        .selected_post_id
        .and_then(|id| state.posts.iter().find(|p| p.id == id))
        .filter(|p| !p.is_system())
        .cloned()
    else {
        return Vec::new();
    };

    let subdomain = server.name.clone();
    let generation = state.workspace_generation;
    let root_post_id = post.id;
    let request_id = state.open_thread(channel_id, post);

    vec![Effect::LoadPostThread {
        generation,
        subdomain,
        channel_id,
        root_post_id,
        from_post: None,
        request_id,
    }]
}

/// Applies loaded thread replies and marks the thread as read up to the latest reply timestamp.
pub(super) fn handle_thread_loaded(state: &mut AppState, page: LoadedThreadPage) -> Vec<Effect> {
    let root_post_id = page.root_post_id;
    let is_older = page.is_older_page;
    state.apply_thread_posts(page);
    if is_older {
        return Vec::new();
    }
    state.mark_unread_thread_read(root_post_id);
    let Some(thread) = state.thread.as_deref() else {
        return Vec::new();
    };
    if thread.root_post_id != root_post_id || thread.reply_count() == 0 {
        return Vec::new();
    }
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let timestamp_ms = thread.latest_timestamp_ms();
    if timestamp_ms == 0 {
        return Vec::new();
    }
    vec![Effect::MarkThreadRead {
        subdomain: server.name.clone(),
        team_id: server.effective_team_id(),
        thread_id: root_post_id,
        timestamp_ms,
    }]
}

/// Fenced failure payload for [`handle_thread_load_failed`].
pub(super) struct ThreadLoadFailure {
    pub(super) generation: u64,
    pub(super) channel_id: Uuid,
    pub(super) root_post_id: Uuid,
    pub(super) request_id: u64,
    pub(super) is_older_page: bool,
    pub(super) message: String,
}

/// Rolls back thread loading/pagination state when the matching thread request fails.
pub(super) fn handle_thread_load_failed(state: &mut AppState, failure: ThreadLoadFailure) {
    if failure.generation != state.workspace_generation {
        return;
    }
    let Some(thread) = state.thread.as_deref_mut() else {
        return;
    };
    let expected_req = if failure.is_older_page {
        thread.older_request_id
    } else {
        thread.request_id
    };
    if thread.channel_id != failure.channel_id
        || thread.root_post_id != failure.root_post_id
        || expected_req != failure.request_id
    {
        return;
    }
    if failure.is_older_page {
        thread.pagination = PaginationState::HasMore;
        thread.stream.posts_revision = thread.stream.posts_revision.wrapping_add(1);
    } else {
        thread.loading = false;
    }
    state.set_error(failure.message);
}

/// Inserts a freshly sent reply into the open thread and marks the thread as read.
pub(super) fn handle_thread_reply_sent(
    state: &mut AppState,
    generation: u64,
    post: Post,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let root_id = post.root_id.unwrap_or(post.id);
    let timestamp_ms = post.create_at;
    state.upsert_thread_reply(post);
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    if timestamp_ms == 0 {
        return Vec::new();
    }
    vec![Effect::MarkThreadRead {
        subdomain: server.name.clone(),
        team_id: server.effective_team_id(),
        thread_id: root_id,
        timestamp_ms,
    }]
}

/// Handles keyboard input when `FocusPane::ThreadMessages` is active.
pub(super) fn handle_thread_messages_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let page = state
        .layout
        .get()
        .thread_stream
        .height
        .saturating_sub(2)
        .max(1);
    match key.code {
        KeyCode::Esc => {
            if state
                .thread
                .as_deref_mut()
                .is_none_or(|t| t.stream.selected_post_id.take().is_none())
            {
                state.close_thread();
            }
            Vec::new()
        }
        KeyCode::Up | KeyCode::Char('k') => {
            state.move_selected_thread_post(-1);
            maybe_prefetch_older_thread_posts(state)
        }
        KeyCode::PageUp => {
            state.scroll_thread_up(page);
            maybe_prefetch_older_thread_posts(state)
        }
        KeyCode::Char('v') => preview_selected_media(state, true),
        KeyCode::Char('o') => open_selected_media(state, true),
        KeyCode::Char('s') => save_selected_media(state, true),
        other => {
            handle_thread_post_action(state, other, page);
            Vec::new()
        }
    }
}

fn handle_thread_post_action(state: &mut AppState, code: KeyCode, page: u16) {
    match code {
        KeyCode::Left | KeyCode::Char('h') => {
            state.focus = if state.is_narrow_thread_only() {
                FocusPane::Sidebar
            } else {
                FocusPane::Messages
            };
            state.sync_composer_focus();
        }
        KeyCode::Char('t') => state.close_thread(),
        KeyCode::Enter => {
            state.focus = FocusPane::ThreadComposer;
            state.sync_composer_focus();
        }
        KeyCode::Down | KeyCode::Char('j') => state.move_selected_thread_post(1),
        KeyCode::PageDown => state.scroll_thread_down(page),
        KeyCode::End | KeyCode::Char('G') => state.scroll_thread_to_bottom(),
        KeyCode::Char('e') => begin_edit_selected_thread_post(state),
        KeyCode::Char('d') => open_delete_confirm_for_selected_thread_post(state),
        KeyCode::Char('r') => open_reaction_picker_for_selected_thread_post(state),
        _ => {}
    }
}

/// Triggers upward pagination (`fromPost` + `direction=up`) when scrolled near the top of a thread.
pub(super) fn maybe_prefetch_older_thread_posts(state: &mut AppState) -> Vec<Effect> {
    let (channel_id, root_post_id, from_post) = {
        let Some(thread) = state.thread.as_deref() else {
            return Vec::new();
        };
        if thread.pagination != PaginationState::HasMore {
            return Vec::new();
        }
        let distance = thread
            .stream
            .last_max_scroll
            .get()
            .saturating_sub(thread.stream.scroll_from_bottom);
        if distance > 15 {
            return Vec::new();
        }
        let Some(oldest) = thread.oldest_reply_id else {
            return Vec::new();
        };
        (thread.channel_id, thread.root_post_id, oldest)
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let generation = state.workspace_generation;
    let request_id = state.next_thread_request_id();
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.pagination = PaginationState::Loading;
        thread.older_request_id = request_id;
        thread.stream.posts_revision = thread.stream.posts_revision.wrapping_add(1);
    }
    vec![Effect::LoadPostThread {
        generation,
        subdomain,
        channel_id,
        root_post_id,
        from_post: Some(from_post),
        request_id,
    }]
}

fn begin_edit_selected_thread_post(state: &mut AppState) {
    let Some(me_id) = state.me.as_ref().map(|m| m.id) else {
        return;
    };
    let Some(thread) = state.thread.as_deref() else {
        return;
    };
    if thread.stream.selected_post_id.is_none() {
        return;
    }
    let Some(post) = thread.stream.selected_own_post(me_id) else {
        state.set_error(rust_i18n::t!("messages.edit_not_owner").into_owned());
        return;
    };
    let (post_id, channel_id, body) = (post.id, post.channel_id, post.message.clone());
    state.editing_post = Some(EditingPost {
        post_id,
        channel_id,
        in_thread: true,
    });
    state.focus = FocusPane::ThreadComposer;
    state.replace_thread_composer_text(&body);
    state.sync_composer_focus();
}

fn open_delete_confirm_for_selected_thread_post(state: &mut AppState) {
    let Some(me_id) = state.me.as_ref().map(|m| m.id) else {
        return;
    };
    let Some(thread) = state.thread.as_deref() else {
        return;
    };
    if thread.stream.selected_post_id.is_none() {
        return;
    }
    let Some(post) = thread.stream.selected_own_post(me_id) else {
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

fn open_reaction_picker_for_selected_thread_post(state: &mut AppState) {
    if let Some(post_id) = state
        .thread
        .as_deref()
        .and_then(|t| t.stream.selected_post_id)
    {
        state.overlay = Overlay::ReactionPicker(ReactionPickerState {
            post_id,
            query: String::new(),
            selected: 0,
        });
        state.sync_composer_focus();
    }
}
