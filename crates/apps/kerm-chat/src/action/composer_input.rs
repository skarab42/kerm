//! Composer keyboard handling: slash completion, history navigation, editing, and typing.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_tui::{ComposerContext, ComposerStyle, DispatchOutcome};
use uuid::Uuid;

use super::{
    Effect, SessionEffect,
    commands::{clipboard_read_effect, submit_composer_message},
    drafts::{sync_channel_draft, sync_thread_draft},
};
use crate::{
    keymap::ChatComposerAction,
    state::{AppState, CompletionVisibility, EditingPost, FocusPane},
};

pub(super) fn handle_composer_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match state.keymap.composer.dispatch(key) {
        DispatchOutcome::Matched(action) => handle_composer_action(state, action, key),
        DispatchOutcome::Pending(_) => Vec::new(),
        DispatchOutcome::Unmatched => handle_composer_fallback_key(state, key),
    }
}

fn handle_composer_action(
    state: &mut AppState,
    action: ChatComposerAction,
    key: KeyEvent,
) -> Vec<Effect> {
    match action {
        ChatComposerAction::EditLastPost if state.editing_post.is_none() => {
            begin_edit_latest_own_post(state)
        }
        ChatComposerAction::EditLastPost => Vec::new(),
        ChatComposerAction::PasteAttachment => clipboard_read_effect(state, false),
        ChatComposerAction::Send => {
            state.inline_cycle.clear();
            submit_composer_message(state)
        }
        ChatComposerAction::Newline => {
            state.inline_cycle.clear();
            state.input_history.reset_navigation();
            state.composer.insert_newline();
            Vec::new()
        }
        ChatComposerAction::ClearInput => {
            state.clear_composer();
            state.protected_channel_draft = None;
            sync_channel_draft(state)
        }
        ChatComposerAction::HistoryPrev => handle_composer_history(state, true, key),
        ChatComposerAction::HistoryNext => handle_composer_history(state, false, key),
    }
}

fn handle_composer_history(state: &mut AppState, older: bool, key: KeyEvent) -> Vec<Effect> {
    let placeholder = state.composer_placeholder();
    let style = ComposerStyle::new(&state.theme, &placeholder, state.is_composer_focused());
    let mut ctx = ComposerContext::new(
        &mut state.composer,
        &mut state.input_history,
        &mut state.completion_visibility,
        style,
    );
    if kerm_tui::step_composer_history(&mut ctx, older) {
        state.inline_cycle.clear();
        return Vec::new();
    }
    handle_composer_fallback_key(state, key)
}

fn handle_composer_fallback_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let completions = state.composer_completions();
    state.inline_cycle.clear();
    let placeholder = state.composer_placeholder();
    let style = ComposerStyle::new(&state.theme, &placeholder, state.is_composer_focused());
    let mut ctx = ComposerContext::new(
        &mut state.composer,
        &mut state.input_history,
        &mut state.completion_visibility,
        style,
    );
    if kerm_tui::apply_composer_fallback_key(&mut ctx, &completions, key) {
        return maybe_emit_typing(state, key);
    }
    Vec::new()
}

/// Applies `Tab` / `Shift+Tab` completion (slash or inline `@mention`/`:emoji:`) on the main
/// composer, returning `true` when the key was consumed.
pub(super) fn try_composer_tab_completion(state: &mut AppState, reverse: bool) -> bool {
    let completions = state.composer_completions();
    if completions.is_empty() {
        return false;
    }
    let placeholder = state.composer_placeholder();
    let focused = state.is_composer_focused();
    let style = ComposerStyle::new(&state.theme, &placeholder, focused);
    if state.is_slash_completion_mode() {
        let mut ctx = ComposerContext {
            textarea: &mut state.composer,
            history: &mut state.input_history,
            visibility: &mut state.completion_visibility,
            style,
        };
        return kerm_tui::handle_composer_tab_key(&mut ctx, &completions, reverse);
    }
    if reverse && state.completion_visibility != CompletionVisibility::Visible {
        return false;
    }
    let applied = kerm_tui::apply_inline_tab_completion(
        &mut state.composer,
        style,
        &mut state.inline_cycle,
        &completions,
        reverse,
    );
    if applied {
        state.input_history.reset_navigation();
        state.completion_visibility = CompletionVisibility::Visible;
    }
    applied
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
            return vec![Effect::Session(SessionEffect::SendTyping {
                channel_id,
                user_id,
            })];
        }
    }
    Vec::new()
}

fn begin_edit_latest_own_post(state: &mut AppState) -> Vec<Effect> {
    let Some(post) = state.latest_own_post() else {
        return Vec::new();
    };
    let (id, ch_id, body) = (post.id, post.channel_id, post.message.clone());
    enter_edit_mode(state, id, ch_id, &body, false)
}

pub(super) fn enter_edit_mode(
    state: &mut AppState,
    post_id: Uuid,
    channel_id: Uuid,
    body: &str,
    in_thread: bool,
) -> Vec<Effect> {
    let effects = if in_thread {
        sync_thread_draft(state)
    } else {
        sync_channel_draft(state)
    };
    state.editing_post = Some(EditingPost {
        post_id,
        channel_id,
        in_thread,
    });
    if in_thread {
        state.focus = FocusPane::ThreadComposer;
        state.replace_thread_composer_text(body);
    } else {
        state.focus = FocusPane::Composer;
        state.replace_composer_text(body);
    }
    state.sync_composer_focus();
    effects
}
