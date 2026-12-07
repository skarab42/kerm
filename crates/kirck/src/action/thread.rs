//! Thread panel actions: opening threads, reading replies, and sending thread replies.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kchat_api::models::post::Post;

use super::Effect;
use crate::state::{AppState, FocusPane, LoadedThreadPage};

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
        request_id,
    }]
}

/// Applies loaded thread replies and marks the thread as read up to the latest reply timestamp.
pub(super) fn handle_thread_loaded(state: &mut AppState, page: LoadedThreadPage) -> Vec<Effect> {
    let root_post_id = page.root_post_id;
    state.apply_thread_posts(page);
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

/// Inserts a freshly sent reply into the open thread and marks the thread as read.
pub(super) fn handle_thread_reply_sent(state: &mut AppState, post: Post) -> Vec<Effect> {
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

/// Handles keyboard input when `FocusPane::ThreadComposer` is active.
pub(super) fn handle_thread_composer_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc => {
            let has_text = state
                .thread
                .as_deref()
                .is_some_and(|t| !t.composer.lines().join("\n").is_empty());
            if has_text {
                state.clear_thread_composer();
            } else {
                state.close_thread();
            }
            Vec::new()
        }
        KeyCode::Enter if is_newline_shortcut(key) => {
            if let Some(thread) = state.thread.as_deref_mut() {
                thread.composer.insert_newline();
            }
            Vec::new()
        }
        KeyCode::Char('j') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            if let Some(thread) = state.thread.as_deref_mut() {
                thread.composer.insert_newline();
            }
            Vec::new()
        }
        KeyCode::Enter => submit_thread_reply(state),
        KeyCode::PageUp => {
            state.scroll_thread_up(10);
            Vec::new()
        }
        KeyCode::PageDown => {
            state.scroll_thread_down(10);
            Vec::new()
        }
        _ => {
            if let Some(thread) = state.thread.as_deref_mut() {
                thread.composer.input(key);
            }
            Vec::new()
        }
    }
}

/// Handles keyboard input when `FocusPane::ThreadMessages` is active.
pub(super) fn handle_thread_messages_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc | KeyCode::Char('t') => {
            state.close_thread();
            Vec::new()
        }
        KeyCode::Enter => {
            state.focus = FocusPane::ThreadComposer;
            state.sync_composer_focus();
            Vec::new()
        }
        KeyCode::Up | KeyCode::Char('k') => {
            state.scroll_thread_up(1);
            Vec::new()
        }
        KeyCode::Down | KeyCode::Char('j') => {
            state.scroll_thread_down(1);
            Vec::new()
        }
        KeyCode::PageUp => {
            let page = state
                .layout
                .get()
                .thread_stream
                .height
                .saturating_sub(2)
                .max(1);
            state.scroll_thread_up(page);
            Vec::new()
        }
        KeyCode::PageDown => {
            let page = state
                .layout
                .get()
                .thread_stream
                .height
                .saturating_sub(2)
                .max(1);
            state.scroll_thread_down(page);
            Vec::new()
        }
        KeyCode::End | KeyCode::Char('G') => {
            state.scroll_thread_to_bottom();
            Vec::new()
        }
        _ => Vec::new(),
    }
}

/// Inserts pasted text into the thread composer when it has focus.
pub(super) fn handle_thread_paste(state: &mut AppState, text: &str) {
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.composer.insert_str(text);
    }
}

fn submit_thread_reply(state: &mut AppState) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let Some((channel_id, root_post_id, raw)) = state.thread.as_deref().map(|thread| {
        (
            thread.channel_id,
            thread.root_post_id,
            thread.composer.lines().join("\n"),
        )
    }) else {
        return Vec::new();
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let subdomain = server.name.clone();
    let generation = state.workspace_generation;
    let message = trimmed.to_owned();
    state.clear_thread_composer();

    vec![Effect::SendThreadReply {
        generation,
        subdomain,
        channel_id,
        root_post_id,
        message,
    }]
}

const fn is_newline_shortcut(key: KeyEvent) -> bool {
    key.modifiers.contains(KeyModifiers::SHIFT) || key.modifiers.contains(KeyModifiers::ALT)
}
