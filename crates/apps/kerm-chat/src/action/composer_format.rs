//! Shared Markdown formatting action handler and composer buffer accessors.

use kerm_chat_core::composer_format::{MarkdownFormatAction, apply_markdown_format};
use kerm_tui::{ComposerStyle, DispatchOutcome, InlineCycleState, InputHistory, event::KeyEvent};
use ratatui_textarea::TextArea;

use super::{
    Effect, composer_input::handle_preview_composer_key, mention_search::sync_mention_search_effect,
};
use crate::{
    keymap::ChatComposerAction,
    state::{AppState, CompletionVisibility},
};

/// Shared top-level composer key dispatcher for main (`in_thread = false`) and thread
/// (`in_thread = true`) composers, handling preview guards and Markdown formatting shortcuts.
pub(super) fn dispatch_composer_key(
    state: &mut AppState,
    in_thread: bool,
    key: KeyEvent,
    on_action: impl FnOnce(&mut AppState, ChatComposerAction, KeyEvent) -> Vec<Effect>,
    on_fallback: impl FnOnce(&mut AppState, KeyEvent) -> Vec<Effect>,
) -> Vec<Effect> {
    let previewing = if in_thread {
        state.is_thread_previewing()
    } else {
        state.is_previewing_channel()
    };
    if previewing {
        return handle_preview_composer_key(state, key);
    }
    match state.keymap.composer.dispatch(key) {
        DispatchOutcome::Matched(ChatComposerAction::ToggleMarkdownPreview) => {
            toggle_composer_preview(state, in_thread);
            Vec::new()
        }
        DispatchOutcome::Matched(action) => match action.markdown_format_action() {
            Some(fmt) => apply_composer_markdown_format(state, in_thread, fmt),
            None => on_action(state, action, key),
        },
        DispatchOutcome::Pending(_) => Vec::new(),
        DispatchOutcome::Unmatched => on_fallback(state, key),
    }
}

fn toggle_composer_preview(state: &mut AppState, in_thread: bool) {
    if state.is_composer_read_only(in_thread) {
        return;
    }
    if in_thread {
        if let Some(thread) = state.thread.as_deref_mut() {
            thread.composer_preview = !thread.composer_preview;
        }
    } else {
        state.composer_preview = !state.composer_preview;
    }
}

/// Mutable references to the active main or thread composer's editing state.
pub(super) struct ComposerParts<'a> {
    pub(super) textarea: &'a mut TextArea<'static>,
    pub(super) history: &'a mut InputHistory,
    pub(super) visibility: &'a mut CompletionVisibility,
    pub(super) inline_cycle: &'a mut InlineCycleState,
}

/// Runs `f` with the [`ComposerStyle`] and [`ComposerParts`] for either the main
/// (`in_thread = false`) or open thread (`in_thread = true`) composer.
///
/// Returns `None` when `in_thread` is `true` and no thread is currently open.
pub(super) fn with_composer_parts<R>(
    state: &mut AppState,
    in_thread: bool,
    f: impl FnOnce(ComposerStyle<'_>, ComposerParts<'_>) -> R,
) -> Option<R> {
    let (placeholder, focused) = if in_thread {
        (
            state.thread_composer_placeholder(),
            state.is_thread_composer_focused(),
        )
    } else {
        (state.composer_placeholder(), state.is_composer_focused())
    };
    let theme = &state.theme;
    let parts = if in_thread {
        let thread = state.thread.as_deref_mut()?;
        ComposerParts {
            textarea: &mut thread.composer,
            history: &mut thread.input_history,
            visibility: &mut thread.completion_visibility,
            inline_cycle: &mut thread.inline_cycle,
        }
    } else {
        ComposerParts {
            textarea: &mut state.composer,
            history: &mut state.input_history,
            visibility: &mut state.completion_visibility,
            inline_cycle: &mut state.inline_cycle,
        }
    };
    let style = ComposerStyle::new(theme, &placeholder, focused);
    Some(f(style, parts))
}

/// Applies `format_action` to the main (`in_thread = false`) or open thread (`in_thread = true`)
/// composer, preserving cursor and selection while respecting read-only guards.
pub(super) fn apply_composer_markdown_format(
    state: &mut AppState,
    in_thread: bool,
    format_action: MarkdownFormatAction,
) -> Vec<Effect> {
    if state.is_composer_read_only(in_thread) {
        return Vec::new();
    }
    let applied = with_composer_parts(state, in_thread, |style, parts| {
        let cursor = parts.textarea.cursor();
        let edit = apply_markdown_format(
            parts.textarea.lines(),
            (cursor.0, cursor.1),
            parts.textarea.selection_range(),
            format_action,
        );
        kerm_tui::replace_composer_text_with_cursor_and_selection(
            parts.textarea,
            style,
            &edit.text,
            edit.cursor,
            edit.selection,
        );
        parts.inline_cycle.clear();
        parts.history.reset_navigation();
        *parts.visibility = CompletionVisibility::Visible;
    });
    if applied.is_none() {
        return Vec::new();
    }
    sync_mention_search_effect(state, in_thread)
        .into_iter()
        .collect()
}
