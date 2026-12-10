//! Thread composer keyboard, paste, and reply/edit submission handlers.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use uuid::Uuid;

use super::{Effect, commands::attach_local_path};
use crate::{attachments::parse_dropped_file_path, state::AppState};

/// Handles keyboard input when `FocusPane::ThreadComposer` is active.
pub(super) fn handle_thread_composer_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc => {
            handle_thread_composer_escape(state);
            Vec::new()
        }
        KeyCode::Char('v') if key.modifiers == KeyModifiers::CONTROL => {
            vec![Effect::ReadClipboardImage { in_thread: true }]
        }
        KeyCode::Enter if is_newline_shortcut(key) => {
            insert_thread_newline(state);
            Vec::new()
        }
        KeyCode::Char('j') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            insert_thread_newline(state);
            Vec::new()
        }
        KeyCode::Enter => submit_thread_composer(state),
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
                kerm_tui::apply_composer_key(&mut thread.composer, key);
            }
            Vec::new()
        }
    }
}

/// Inserts pasted text into the thread composer (or attaches a dropped local file).
pub(super) fn handle_thread_paste(state: &mut AppState, text: &str) {
    if let Some(path) = parse_dropped_file_path(text) {
        attach_local_path(state, path, true);
        return;
    }
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.composer.insert_str(text);
    }
}

fn handle_thread_composer_escape(state: &mut AppState) {
    if state.editing_post.is_some_and(|e| e.in_thread) {
        state.editing_post = None;
        state.clear_thread_composer();
        return;
    }
    let cleared_attachments = state
        .thread
        .as_deref_mut()
        .is_some_and(|t| !std::mem::take(&mut t.pending_attachments).is_empty());
    if cleared_attachments {
        state.set_info(rust_i18n::t!("attach.cleared").into_owned());
        return;
    }
    let has_text = state
        .thread
        .as_deref()
        .is_some_and(|t| !t.composer.lines().join("\n").is_empty());
    if has_text {
        state.clear_thread_composer();
    } else {
        state.close_thread();
    }
}

fn insert_thread_newline(state: &mut AppState) {
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.composer.insert_newline();
    }
}

fn submit_thread_composer(state: &mut AppState) -> Vec<Effect> {
    let Some(subdomain) = state.active_server().map(|s| s.name.clone()) else {
        return Vec::new();
    };
    let Some((channel_id, root_post_id, message, has_attachments)) = read_thread_draft(state)
    else {
        return Vec::new();
    };
    if message.is_empty() && !has_attachments {
        return Vec::new();
    }
    let generation = state.workspace_generation;
    if let Some(editing) = state.editing_post.filter(|e| e.in_thread) {
        return submit_thread_edit(state, subdomain, editing.post_id, message);
    }
    if let Some(path) = parse_dropped_file_path(&message) {
        state.clear_thread_composer();
        attach_local_path(state, path, true);
        return Vec::new();
    }
    let attachments = state
        .thread
        .as_deref_mut()
        .map_or_default(|t| std::mem::take(&mut t.pending_attachments));
    state.clear_thread_composer();
    vec![if attachments.is_empty() {
        Effect::SendThreadReply {
            generation,
            subdomain,
            channel_id,
            root_post_id,
            message,
        }
    } else {
        Effect::SendMessageWithAttachments {
            generation,
            subdomain,
            channel_id,
            root_post_id: Some(root_post_id),
            message,
            attachments,
        }
    }]
}

fn read_thread_draft(state: &AppState) -> Option<(Uuid, Uuid, String, bool)> {
    state.thread.as_deref().map(|t| {
        (
            t.channel_id,
            t.root_post_id,
            t.composer.lines().join("\n").trim().to_owned(),
            !t.pending_attachments.is_empty(),
        )
    })
}

fn submit_thread_edit(
    state: &mut AppState,
    subdomain: kerm_chat_api::Subdomain,
    post_id: Uuid,
    message: String,
) -> Vec<Effect> {
    if message.is_empty() {
        return Vec::new();
    }
    state.editing_post = None;
    state.clear_thread_composer();
    vec![Effect::EditPost {
        generation: state.workspace_generation,
        subdomain,
        post_id,
        message,
    }]
}

const fn is_newline_shortcut(key: KeyEvent) -> bool {
    key.modifiers.contains(KeyModifiers::SHIFT) || key.modifiers.contains(KeyModifiers::ALT)
}
