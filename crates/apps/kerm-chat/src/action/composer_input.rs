//! Composer keyboard handling: slash completion, history navigation, editing, and typing.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_tui::{ComposerContext, ComposerKeyOutcome, ComposerStyle};
use uuid::Uuid;

use super::{
    Effect, SessionEffect,
    commands::{clipboard_read_effect, submit_composer_message},
    drafts::{sync_channel_draft, sync_thread_draft},
};
use crate::state::{AppState, EditingPost, FocusPane};

pub(super) fn handle_composer_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Char('e')
        && key.modifiers == KeyModifiers::CONTROL
        && state.editing_post.is_none()
    {
        return begin_edit_latest_own_post(state);
    }

    if key.code == KeyCode::Char('v') && key.modifiers == KeyModifiers::CONTROL {
        return clipboard_read_effect(state, false);
    }

    let completions = state.composer_completions();
    state.inline_cycle.clear();
    let placeholder = state.composer_placeholder();
    let focused = state.is_composer_focused();
    let mut ctx = ComposerContext {
        textarea: &mut state.composer,
        history: &mut state.input_history,
        visibility: &mut state.completion_visibility,
        style: ComposerStyle::new(&state.theme, &placeholder, focused),
    };
    match kerm_tui::handle_composer_edit_key(&mut ctx, &completions, key) {
        ComposerKeyOutcome::Submit => submit_composer_message(state),
        ComposerKeyOutcome::Handled
            if key.code == KeyCode::Char('u') && key.modifiers.contains(KeyModifiers::CONTROL) =>
        {
            state.protected_channel_draft = None;
            sync_channel_draft(state)
        }
        ComposerKeyOutcome::Handled => Vec::new(),
        ComposerKeyOutcome::Edited => maybe_emit_typing(state, key),
    }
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
    if reverse && state.completion_visibility != crate::state::CompletionVisibility::Visible {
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
        state.completion_visibility = crate::state::CompletionVisibility::Visible;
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
