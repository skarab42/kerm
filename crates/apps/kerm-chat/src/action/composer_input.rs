//! Composer keyboard handling: slash completion, history navigation, editing, and typing.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use uuid::Uuid;

use super::{Effect, commands::submit_composer_message};
use crate::{
    command::{ghost_suffix, next_completion, prev_completion},
    state::{AppState, CompletionVisibility, EditingPost, FocusPane},
};

pub(super) fn handle_composer_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Char('e')
        && key.modifiers == KeyModifiers::CONTROL
        && state.editing_post.is_none()
    {
        begin_edit_latest_own_post(state);
        return Vec::new();
    }

    if key.code == KeyCode::Char('v') && key.modifiers == KeyModifiers::CONTROL {
        return vec![Effect::ReadClipboardImage { in_thread: false }];
    }

    if key.code == KeyCode::Char('j') && key.modifiers == KeyModifiers::CONTROL {
        state.input_history.reset_navigation();
        state.composer.insert_newline();
        return Vec::new();
    }

    if key.code == KeyCode::Enter {
        let is_newline = key.modifiers.contains(KeyModifiers::SHIFT)
            || key.modifiers.contains(KeyModifiers::ALT);
        if is_newline {
            state.input_history.reset_navigation();
            state.composer.insert_newline();
            return Vec::new();
        }
        return submit_composer_message(state);
    }

    if key.code == KeyCode::Right
        && key.modifiers == KeyModifiers::NONE
        && try_accept_ghost_completion(state)
    {
        return Vec::new();
    }

    if try_navigate_history(state, key) {
        return Vec::new();
    }

    state.completion_visibility = CompletionVisibility::Visible;
    state.input_history.reset_navigation();
    kerm_tui::apply_composer_key(&mut state.composer, key);
    maybe_emit_typing(state, key)
}

pub(super) fn try_autocomplete_slash(state: &mut AppState, direction: isize) -> bool {
    let completions = state.slash_completions();
    let current = state.composer.lines().join("\n");
    let replacement = if direction >= 0 {
        next_completion(&current, &completions)
    } else {
        prev_completion(&current, &completions)
    };
    let Some(replacement) = replacement else {
        return false;
    };
    let owned = replacement.to_owned();
    state.completion_visibility = CompletionVisibility::Visible;
    state.input_history.reset_navigation();
    state.replace_composer_text(&owned);
    true
}

fn try_accept_ghost_completion(state: &mut AppState) -> bool {
    if state.completion_visibility != CompletionVisibility::Visible
        || state.composer.lines().len() != 1
    {
        return false;
    }
    let line = state.composer.lines()[0].as_str();
    let col = state.composer.cursor().1;
    if col < line.chars().count() {
        return false;
    }
    let completions = state.slash_completions();
    if ghost_suffix(line, &completions).is_none() {
        return false;
    }
    let Some(first) = completions.first() else {
        return false;
    };
    let owned = first.insert.clone();
    state.input_history.reset_navigation();
    state.replace_composer_text(&owned);
    true
}

fn try_navigate_history(state: &mut AppState, key: KeyEvent) -> bool {
    if key.modifiers != KeyModifiers::NONE {
        return false;
    }
    let row = state.composer.cursor().0;
    match key.code {
        KeyCode::Up if row == 0 => {
            let current = state.composer.lines().join("\n");
            if let Some(entry) = state.input_history.older(&current) {
                state.replace_composer_text_at_start(&entry);
                return true;
            }
            false
        }
        KeyCode::Down
            if state.input_history.is_browsing()
                && row.saturating_add(1) >= state.composer.lines().len() =>
        {
            if let Some(entry) = state.input_history.newer() {
                state.replace_composer_text(&entry);
                return true;
            }
            false
        }
        _ => false,
    }
}

fn maybe_emit_typing(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let is_command = state
        .composer
        .lines()
        .first()
        .is_some_and(|line| line.trim_start().starts_with('/'));
    if !is_command
        && matches!(key.code, KeyCode::Char(ch) if !ch.is_control())
        && !key.modifiers.contains(KeyModifiers::CONTROL)
        && !key.modifiers.contains(KeyModifiers::ALT)
        && let (Some(channel_id), Some(me)) = (state.active_channel_id, state.me.as_ref())
    {
        let user_id = me.id;
        if state.should_emit_local_typing() {
            return vec![Effect::SendTyping {
                channel_id,
                user_id,
            }];
        }
    }
    Vec::new()
}

fn begin_edit_latest_own_post(state: &mut AppState) {
    let Some(post) = state.latest_own_post() else {
        return;
    };
    let (id, ch_id, body) = (post.id, post.channel_id, post.message.clone());
    enter_edit_mode(state, id, ch_id, &body);
}

pub(super) fn enter_edit_mode(state: &mut AppState, post_id: Uuid, channel_id: Uuid, body: &str) {
    state.editing_post = Some(EditingPost {
        post_id,
        channel_id,
        in_thread: false,
    });
    state.focus = FocusPane::Composer;
    state.replace_composer_text(body);
    state.sync_composer_focus();
}
