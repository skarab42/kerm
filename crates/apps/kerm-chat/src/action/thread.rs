//! Thread panel actions: opening threads, reading/selecting replies, and edit/delete/react/reply.

use crossterm::event::{KeyCode, KeyEvent};
use kerm_chat_api::models::post::Post;
use uuid::Uuid;

use super::{
    Effect, MarkThreadReadParams, PostEffect, QueryEffect, ThreadLoadParams,
    drafts::{close_thread_with_draft_sync, sync_thread_draft},
    jump::jump_to_selected_permalink,
    media::{open_selected_media, preview_selected_media, save_selected_media},
    messages_input::{
        begin_edit_selected_post, copy_selected_post_text, open_delete_confirm_for_selected_post,
        open_reaction_picker_for_selected_post,
    },
    search::toggle_bookmark_selected_post,
};
use crate::state::{AppState, FocusPane, LoadedThreadPage, MessageStreamState, PaginationState};

/// Opens the thread for the currently selected post in `Messages` and focuses `ThreadComposer`.
pub(super) fn open_selected_post_thread(state: &mut AppState) -> Vec<Effect> {
    let Some(channel_id) = state.active_channel_id else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let Some(post) = state.stream.selected_post().cloned() else {
        return Vec::new();
    };

    let subdomain = server.name.clone();
    let generation = state.workspace_generation;
    let root_post_id = post.id;
    let mut effects = sync_thread_draft(state);
    let request_id = state.open_thread(channel_id, post);

    effects.push(Effect::Query(QueryEffect::LoadPostThread(
        ThreadLoadParams {
            generation,
            subdomain,
            channel_id,
            root_post_id,
            from_post: None,
            request_id,
        },
    )));
    effects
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
    vec![Effect::Post(PostEffect::MarkThreadRead(
        MarkThreadReadParams {
            generation: state.workspace_generation,
            subdomain: server.name.clone(),
            team_id: server.effective_team_id(),
            thread_id: root_post_id,
            timestamp_ms,
        },
    ))]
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
    if !thread.matches_request(
        failure.channel_id,
        failure.root_post_id,
        failure.request_id,
        failure.is_older_page,
    ) {
        return;
    }
    if failure.is_older_page {
        thread.pagination = PaginationState::HasMore;
        thread.stream.bump_revision();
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
    vec![Effect::Post(PostEffect::MarkThreadRead(
        MarkThreadReadParams {
            generation: state.workspace_generation,
            subdomain: server.name.clone(),
            team_id: server.effective_team_id(),
            thread_id: root_id,
            timestamp_ms,
        },
    ))]
}

/// Handles keyboard input when `FocusPane::ThreadMessages` is active.
pub(super) fn handle_thread_messages_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let page = MessageStreamState::page_step(state.layout.get().thread_stream.height);
    match key.code {
        KeyCode::Esc => {
            if state
                .thread
                .as_deref_mut()
                .is_none_or(|t| t.stream.selected_post_id.take().is_none())
            {
                return close_thread_with_draft_sync(state);
            }
            Vec::new()
        }
        KeyCode::Char('t') => close_thread_with_draft_sync(state),
        KeyCode::Up | KeyCode::Char('k') => {
            state.move_selected_thread_post(-1);
            maybe_prefetch_older_thread_posts(state)
        }
        KeyCode::PageUp => {
            state.scroll_thread_up(page);
            maybe_prefetch_older_thread_posts(state)
        }
        KeyCode::Char('e') => begin_edit_selected_post(state, true),
        KeyCode::Char('g') => jump_to_selected_permalink(state, true),
        KeyCode::Char('y') => copy_selected_post_text(state, true),
        KeyCode::Char('b') => toggle_bookmark_selected_post(state, true),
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
        KeyCode::Enter => {
            state.focus = FocusPane::ThreadComposer;
            state.sync_composer_focus();
        }
        KeyCode::Down | KeyCode::Char('j') => state.move_selected_thread_post(1),
        KeyCode::PageDown => state.scroll_thread_down(page),
        KeyCode::End | KeyCode::Char('G') => state.scroll_thread_to_bottom(),
        KeyCode::Char('d') => open_delete_confirm_for_selected_post(state, true),
        KeyCode::Char('r') => open_reaction_picker_for_selected_post(state, true),
        _ => {}
    }
}

/// Triggers upward pagination (`fromPost` + `direction=up`) when scrolled near the top of a thread.
pub(super) fn maybe_prefetch_older_thread_posts(state: &mut AppState) -> Vec<Effect> {
    let (channel_id, root_post_id, from_post) = {
        let Some(thread) = state.thread.as_deref() else {
            return Vec::new();
        };
        if !thread.stream.should_prefetch_older(thread.pagination) {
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
        thread.stream.bump_revision();
    }
    vec![Effect::Query(QueryEffect::LoadPostThread(
        ThreadLoadParams {
            generation,
            subdomain,
            channel_id,
            root_post_id,
            from_post: Some(from_post),
            request_id,
        },
    ))]
}
