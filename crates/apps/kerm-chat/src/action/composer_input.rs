//! Composer keyboard handling: slash completion, history navigation, editing, and typing.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_core::typing::TypingScope;
use kerm_tui::{ComposerContext, ComposerStyle, DispatchOutcome, is_bare_printable_char};
use uuid::Uuid;

use super::{
    Effect, PostEffect, SessionEffect,
    attach::clipboard_read_effect,
    channel_preview::{guard_preview_mutation, join_previewed_channel},
    composer_submit::{ComposerTarget, submit_composer},
    drafts::{sync_channel_draft, sync_thread_draft},
    mention_search::{cancel_mention_search_effect, sync_mention_search_effect},
};
use crate::{
    command::{DomainSlashCommand, ParsedInput, SlashCommand, parse_input},
    keymap::ChatComposerAction,
    state::{AppState, CompletionVisibility, EditingPost, FocusPane},
};

pub(super) fn handle_composer_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if state.is_previewing_channel() {
        return handle_preview_composer_key(state, key);
    }
    match state.keymap.composer.dispatch(key) {
        DispatchOutcome::Matched(action) => handle_composer_action(state, action, key),
        DispatchOutcome::Pending(_) => Vec::new(),
        DispatchOutcome::Unmatched => handle_composer_fallback_key(state, key),
    }
}

pub(super) fn handle_preview_composer_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let outcome = state.keymap.composer.dispatch(key);
    if matches!(outcome, DispatchOutcome::Matched(ChatComposerAction::Send))
        || (key.code == KeyCode::Enter && key.modifiers == KeyModifiers::NONE)
    {
        return join_previewed_channel(state);
    }
    if matches!(
        outcome,
        DispatchOutcome::Matched(ChatComposerAction::MessagePriority)
    ) {
        return super::priority::open_priority_picker_from_composer(state, false);
    }
    if is_bare_printable_char(key) {
        guard_preview_mutation(state);
    }
    Vec::new()
}

fn handle_composer_action(
    state: &mut AppState,
    action: ChatComposerAction,
    key: KeyEvent,
) -> Vec<Effect> {
    match action {
        ChatComposerAction::EditLastPost if !state.is_editing_in(false) => {
            begin_edit_latest_own_post(state, false)
        }
        ChatComposerAction::EditLastPost => Vec::new(),
        ChatComposerAction::PasteAttachment => clipboard_read_effect(state, false),
        ChatComposerAction::ScheduleMessage => {
            super::schedule_modal::open_schedule_modal_from_composer(state, false)
        }
        ChatComposerAction::MessagePriority => {
            super::priority::open_priority_picker_from_composer(state, false)
        }
        ChatComposerAction::Send => {
            state.inline_cycle.clear();
            let mut effects = submit_composer(state, false);
            effects.extend(cancel_mention_search_effect(state));
            effects
        }
        ChatComposerAction::Newline => {
            state.inline_cycle.clear();
            state.input_history.reset_navigation();
            state.composer.insert_newline();
            cancel_mention_search_effect(state).into_iter().collect()
        }
        ChatComposerAction::ClearInput => {
            state.clear_composer();
            state.composer_priority.reset();
            state.drafts.protected_channel_draft = None;
            let mut effects = sync_channel_draft(state);
            effects.extend(cancel_mention_search_effect(state));
            effects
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
        return sync_mention_search_effect(state, false)
            .into_iter()
            .collect();
    }
    handle_composer_fallback_key(state, key)
}

fn handle_composer_fallback_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let completions = state.completions_for(false);
    state.inline_cycle.clear();
    let mut effects = if with_composer_ctx(state, |ctx| {
        kerm_tui::apply_composer_fallback_key(ctx, &completions, key)
    }) {
        maybe_emit_typing(state, key, false)
    } else {
        Vec::new()
    };
    effects.extend(sync_mention_search_effect(state, false));
    effects
}

fn composer_placeholder_and_focus(state: &AppState, in_thread: bool) -> (String, bool) {
    if in_thread {
        (
            state.thread_composer_placeholder(),
            state.is_thread_composer_focused(),
        )
    } else {
        (state.composer_placeholder(), state.is_composer_focused())
    }
}

/// Applies `Tab` / `Shift+Tab` completion (slash or inline `@mention`/`:emoji:`) on the main
/// (`in_thread = false`) or open thread (`in_thread = true`) composer, returning `true` when
/// the key was consumed.
pub(super) fn try_tab_completion(state: &mut AppState, in_thread: bool, reverse: bool) -> bool {
    let completions = state.completions_for(in_thread);
    if completions.is_empty() {
        return false;
    }
    let is_slash = state.is_slash_completion_mode(in_thread);
    let (placeholder, focused) = composer_placeholder_and_focus(state, in_thread);
    let style = ComposerStyle::new(&state.theme, &placeholder, focused);
    let (textarea, history, visibility, inline_cycle) = if in_thread {
        let Some(thread) = state.thread.as_deref_mut() else {
            return false;
        };
        (
            &mut thread.composer,
            &mut thread.input_history,
            &mut thread.completion_visibility,
            &mut thread.inline_cycle,
        )
    } else {
        (
            &mut state.composer,
            &mut state.input_history,
            &mut state.completion_visibility,
            &mut state.inline_cycle,
        )
    };
    if is_slash {
        let mut ctx = ComposerContext::new(textarea, history, visibility, style);
        return kerm_tui::handle_composer_tab_key(&mut ctx, &completions, reverse);
    }
    if reverse && *visibility != CompletionVisibility::Visible {
        return false;
    }
    let applied =
        kerm_tui::apply_inline_tab_completion(textarea, style, inline_cycle, &completions, reverse);
    if applied {
        history.reset_navigation();
        *visibility = CompletionVisibility::Visible;
    }
    applied
}

pub(super) fn maybe_emit_typing(
    state: &mut AppState,
    key: KeyEvent,
    in_thread: bool,
) -> Vec<Effect> {
    let (channel_id, parent_id, is_command) = if in_thread {
        let Some(thread) = state.thread.as_deref() else {
            return Vec::new();
        };
        let is_cmd = thread
            .composer
            .lines()
            .first()
            .is_some_and(|line| line.trim_start().starts_with('/'));
        (
            Some(thread.session.channel_id),
            Some(thread.session.root_post_id),
            is_cmd,
        )
    } else {
        let is_cmd = state
            .composer
            .lines()
            .first()
            .is_some_and(|line| line.trim_start().starts_with('/'));
        (state.active_channel_id, None, is_cmd)
    };
    if !is_command
        && is_bare_printable_char(key)
        && let (Some(channel_id), Some(me)) = (channel_id, state.me.as_ref())
        && !state.is_channel_deactivated_dm(channel_id)
    {
        let user_id = me.id;
        let scope = TypingScope {
            channel_id,
            parent_id,
        };
        if state.should_emit_local_typing(scope) {
            return vec![Effect::Session(SessionEffect::SendTyping {
                channel_id,
                parent_id,
                user_id,
            })];
        }
    }
    Vec::new()
}

pub(super) fn begin_edit_latest_own_post(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some(post) = state.latest_own_post(in_thread) else {
        return Vec::new();
    };
    let (id, ch_id, body) = (post.id, post.channel_id, post.message.clone());
    enter_edit_mode(state, id, ch_id, &body, in_thread)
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
        state.composer_priority.reset();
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
    if let Some(entry) = state
        .editing_scheduled
        .as_ref()
        .filter(|e| e.root_id.is_some() == in_thread)
    {
        if let ParsedInput::Command(SlashCommand::Domain(DomainSlashCommand::Priority(arg))) =
            parse_input(trimmed)
        {
            let target = entry
                .root_id
                .map_or(ComposerTarget::Channel, |root_post_id| {
                    ComposerTarget::Thread {
                        channel_id: entry.channel_id,
                        root_post_id,
                    }
                });
            let body = entry.message.clone();
            if in_thread {
                state.replace_thread_composer_text(&body);
            } else {
                state.replace_composer_text(&body);
            }
            return Some(super::priority::cmd_priority(state, target, arg.as_deref()));
        }
        if trimmed.is_empty() {
            return Some(Vec::new());
        }
        if !super::composer_submit::ensure_post_length_within_limit(state, trimmed) {
            return Some(Vec::new());
        }
        if let Some(entry) = state.editing_scheduled.take() {
            return Some(super::scheduled::submit_scheduled_edit(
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
    if !super::composer_submit::ensure_post_length_within_limit(state, trimmed) {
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
