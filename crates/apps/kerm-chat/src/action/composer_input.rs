//! Composer keyboard handling: slash completion, history navigation, editing, and typing.

use crossterm::event::KeyEvent;
use kerm_tui::{ComposerContext, ComposerStyle, DispatchOutcome, is_bare_printable_char};
use uuid::Uuid;

use super::{
    Effect, PostEffect, SessionEffect,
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
        ChatComposerAction::EditLastPost if !state.is_editing_in(false) => {
            begin_edit_latest_own_post(state)
        }
        ChatComposerAction::EditLastPost => Vec::new(),
        ChatComposerAction::PasteAttachment => clipboard_read_effect(state, false),
        ChatComposerAction::ScheduleMessage => {
            super::schedule_modal::open_schedule_modal_from_composer(state, false)
        }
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
            state.drafts.protected_channel_draft = None;
            sync_channel_draft(state)
        }
        ChatComposerAction::HistoryPrev => handle_composer_history(state, true, key),
        ChatComposerAction::HistoryNext => handle_composer_history(state, false, key),
    }
}

fn with_composer_ctx<R>(
    state: &mut AppState,
    f: impl FnOnce(&mut ComposerContext<'_, '_>) -> R,
) -> R {
    let placeholder = state.composer_placeholder();
    let style = ComposerStyle::new(&state.theme, &placeholder, state.is_composer_focused());
    let mut ctx = ComposerContext::new(
        &mut state.composer,
        &mut state.input_history,
        &mut state.completion_visibility,
        style,
    );
    f(&mut ctx)
}

fn handle_composer_history(state: &mut AppState, older: bool, key: KeyEvent) -> Vec<Effect> {
    if with_composer_ctx(state, |ctx| kerm_tui::step_composer_history(ctx, older)) {
        state.inline_cycle.clear();
        return Vec::new();
    }
    handle_composer_fallback_key(state, key)
}

fn handle_composer_fallback_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let completions = state.composer_completions();
    state.inline_cycle.clear();
    if with_composer_ctx(state, |ctx| {
        kerm_tui::apply_composer_fallback_key(ctx, &completions, key)
    }) {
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
        && is_bare_printable_char(key)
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
    if let Some(prev) = state.editing_scheduled.as_ref()
        && prev.root_id.is_some() != in_thread
    {
        state.exit_edit_mode(prev.root_id.is_some());
    }
    state.editing_scheduled = None;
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

pub(super) fn try_submit_active_edit(
    state: &mut AppState,
    in_thread: bool,
    trimmed: &str,
) -> Option<Vec<Effect>> {
    if let Some(editing) = state.editing_post.filter(|e| e.in_thread == in_thread) {
        return Some(submit_post_edit(state, editing, trimmed));
    }
    if state
        .editing_scheduled
        .as_ref()
        .is_some_and(|e| e.root_id.is_some() == in_thread)
    {
        if trimmed.is_empty() {
            return Some(Vec::new());
        }
        if let Some(entry) = state.editing_scheduled.take() {
            return Some(super::schedule_modal::submit_scheduled_edit(
                state, entry, trimmed,
            ));
        }
    }
    None
}

fn submit_post_edit(state: &mut AppState, editing: EditingPost, trimmed: &str) -> Vec<Effect> {
    if trimmed.is_empty() {
        return Vec::new();
    }
    let message = trimmed.to_owned();
    state.exit_edit_mode(editing.in_thread);
    state.clear_banner();
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    vec![Effect::Post(PostEffect::EditPost {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        post_id: editing.post_id,
        message,
    })]
}
