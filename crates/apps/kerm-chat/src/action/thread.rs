//! Thread panel actions: opening threads, reading/selecting replies, and edit/delete/react/reply.

use crossterm::event::{KeyCode, KeyEvent};
use uuid::Uuid;

use super::{
    Effect, MarkThreadReadParams, PostEffect, QueryEffect, SentPost, ThreadAction,
    ThreadLoadParams,
    drafts::{clear_sent_draft_if_unchanged, close_thread_with_draft_sync, sync_thread_draft},
    jump::jump_to_selected_permalink,
    media::{open_selected_media, preview_selected_media, save_selected_media},
    messages_input::{
        begin_edit_selected_post, copy_selected_post_text, open_delete_confirm_for_selected_post,
        open_reaction_picker_for_selected_post,
    },
    search::toggle_bookmark_selected_post,
};
use crate::state::{AppState, FocusPane, LoadedThreadPage, MessageStreamState, PaginationState};

/// Reduces thread loading and reply result actions.
pub(super) fn reduce_thread(state: &mut AppState, action: ThreadAction) -> Vec<Effect> {
    match action {
        ThreadAction::Loaded(page) => handle_thread_loaded(state, *page),
        ThreadAction::LoadFailed {
            generation,
            channel_id,
            root_post_id,
            request_id,
            is_older_page,
            message,
        } => {
            handle_thread_load_failed(
                state,
                ThreadLoadFailure {
                    generation,
                    channel_id,
                    root_post_id,
                    request_id,
                    is_older_page,
                    message,
                },
            );
            Vec::new()
        }
        ThreadAction::ReplySent { generation, sent } => {
            handle_thread_reply_sent(state, generation, *sent)
        }
        ThreadAction::ReplyFailed {
            generation,
            channel_id,
            root_post_id,
            message,
        } => {
            handle_thread_reply_failed(
                state,
                ThreadReplyFailure {
                    generation,
                    channel_id,
                    root_post_id,
                    message,
                },
            );
            Vec::new()
        }
    }
}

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

/// Fenced failure payload for [`handle_thread_reply_failed`].
pub(super) struct ThreadReplyFailure {
    pub(super) generation: u64,
    pub(super) channel_id: Uuid,
    pub(super) root_post_id: Uuid,
    pub(super) message: String,
}

/// Inserts a freshly sent reply into the open thread, clears its submission and draft,
/// and marks the thread as read.
pub(super) fn handle_thread_reply_sent(
    state: &mut AppState,
    generation: u64,
    sent: SentPost,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let channel_id = sent.post.channel_id;
    let root_id = sent.post.root_id.unwrap_or(sent.post.id);
    let timestamp_ms = sent.post.create_at;
    let sent_message = sent.post.message.clone();
    clear_sent_thread_submission(state, channel_id, root_id);
    let mut effects = clear_sent_draft_if_unchanged(
        state,
        channel_id,
        Some(root_id),
        &sent.draft_policy,
        &sent_message,
    );
    state.upsert_thread_reply(sent.post);
    if timestamp_ms != 0
        && let Some(server) = state.active_server()
    {
        effects.push(Effect::Post(PostEffect::MarkThreadRead(
            MarkThreadReadParams {
                generation: state.workspace_generation,
                subdomain: server.name.clone(),
                team_id: server.effective_team_id(),
                thread_id: root_id,
                timestamp_ms,
            },
        )));
    }
    effects
}

/// Releases the in-flight guard for a failed thread reply and surfaces the error banner,
/// leaving composer text, pending attachments, and any saved draft intact for retry.
pub(super) fn handle_thread_reply_failed(state: &mut AppState, failure: ThreadReplyFailure) {
    if failure.generation != state.workspace_generation {
        return;
    }
    if let Some(thread) = state.thread.as_deref_mut()
        && thread.channel_id == failure.channel_id
        && thread.root_post_id == failure.root_post_id
    {
        thread.in_flight_reply = None;
    }
    if state.active_channel_id == Some(failure.channel_id) {
        state.set_error(failure.message);
    }
}

fn clear_sent_thread_submission(state: &mut AppState, channel_id: Uuid, root_id: Uuid) {
    let editing_in_thread = state.editing_post.is_some_and(|e| e.in_thread);
    let Some(thread) = state.thread.as_deref_mut() else {
        return;
    };
    if thread.channel_id != channel_id || thread.root_post_id != root_id {
        return;
    }
    let Some(sent) = thread.in_flight_reply.take() else {
        return;
    };
    if thread.pending_attachments == sent.attachments {
        thread.pending_attachments.clear();
    }
    if !editing_in_thread && thread.composer.lines().join("\n").trim() == sent.message {
        state.clear_thread_composer();
    }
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
