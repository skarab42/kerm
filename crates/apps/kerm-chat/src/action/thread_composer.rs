//! Thread composer keyboard, paste, and reply/edit submission handlers.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_core::attachments::{PendingAttachment, parse_dropped_file_path};
use kerm_tui::{
    CommonNavAction, CompletionVisibility, ComposerStyle, DispatchOutcome, is_bare_printable_char,
};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    DraftClearPolicy, Effect, PostEffect, SendAttachmentsParams,
    commands::{attach_local_path, clipboard_read_effect},
    composer_input::try_submit_active_edit,
    drafts::{close_thread_with_draft_sync, sync_thread_draft},
    params::ThreadReplyParams,
};
use crate::{
    keymap::ChatComposerAction,
    state::{AppState, InFlightThreadReply, MessageStreamState},
};

/// Handles keyboard input when `FocusPane::ThreadComposer` is active.
pub(super) fn handle_thread_composer_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match state.keymap.composer.dispatch(key) {
        DispatchOutcome::Matched(ChatComposerAction::ClearInput) => {
            state.clear_thread_composer();
            sync_thread_draft(state)
        }
        DispatchOutcome::Matched(ChatComposerAction::PasteAttachment) => {
            clipboard_read_effect(state, true)
        }
        DispatchOutcome::Matched(ChatComposerAction::ScheduleMessage) => {
            super::schedule_modal::open_schedule_modal_from_composer(state, true)
        }
        DispatchOutcome::Matched(ChatComposerAction::Newline) => {
            insert_thread_newline(state);
            Vec::new()
        }
        DispatchOutcome::Matched(ChatComposerAction::Send) => {
            if let Some(thread) = state.thread.as_deref_mut() {
                thread.inline_cycle.clear();
            }
            submit_thread_composer(state)
        }
        DispatchOutcome::Matched(ChatComposerAction::EditLastPost)
        | DispatchOutcome::Pending(_) => Vec::new(),
        DispatchOutcome::Matched(
            ChatComposerAction::HistoryPrev | ChatComposerAction::HistoryNext,
        )
        | DispatchOutcome::Unmatched => handle_thread_composer_fallback(state, key),
    }
}

fn handle_thread_composer_fallback(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Right && key.modifiers == KeyModifiers::NONE {
        if !try_accept_thread_ghost(state) {
            apply_thread_composer_edit(state, key);
        }
        return Vec::new();
    }
    if state.keymap.common.nav.is_pending() || !is_bare_printable_char(key) {
        match state.keymap.common.nav.dispatch(key) {
            DispatchOutcome::Matched(CommonNavAction::PageUp) => {
                let page = MessageStreamState::page_step(state.layout.get().thread_stream.height);
                state.scroll_thread_up(page);
                return super::thread::maybe_prefetch_older_thread_posts(state);
            }
            DispatchOutcome::Matched(CommonNavAction::PageDown) => {
                let page = MessageStreamState::page_step(state.layout.get().thread_stream.height);
                state.scroll_thread_down(page);
                return Vec::new();
            }
            DispatchOutcome::Pending(_) => return Vec::new(),
            _ => {}
        }
    }
    apply_thread_composer_edit(state, key);
    Vec::new()
}

fn apply_thread_composer_edit(state: &mut AppState, key: KeyEvent) {
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.inline_cycle.clear();
        thread.completion_visibility = CompletionVisibility::Visible;
        kerm_tui::apply_composer_key(&mut thread.composer, key);
    }
}

fn with_thread_completion_ctx(
    state: &mut AppState,
    f: impl FnOnce(
        &mut crate::state::ThreadState,
        ComposerStyle<'_>,
        &[kerm_tui::SlashCompletion],
    ) -> bool,
) -> bool {
    let completions = state.thread_completions();
    if completions.is_empty() {
        return false;
    }
    let focused = state.is_thread_composer_focused();
    let placeholder = t!("thread.reply_placeholder").into_owned();
    let theme = &state.theme;
    let Some(thread) = state.thread.as_deref_mut() else {
        return false;
    };
    let style = ComposerStyle::new(theme, &placeholder, focused);
    f(thread, style, &completions)
}

/// Applies `Tab` / `Shift+Tab` inline completion on the open thread composer, returning `true`
/// when the key was consumed.
pub(super) fn try_thread_tab_completion(state: &mut AppState, reverse: bool) -> bool {
    with_thread_completion_ctx(state, |thread, style, completions| {
        if reverse && thread.completion_visibility != CompletionVisibility::Visible {
            return false;
        }
        let applied = kerm_tui::apply_inline_tab_completion(
            &mut thread.composer,
            style,
            &mut thread.inline_cycle,
            completions,
            reverse,
        );
        if applied {
            thread.completion_visibility = CompletionVisibility::Visible;
        }
        applied
    })
}

fn try_accept_thread_ghost(state: &mut AppState) -> bool {
    with_thread_completion_ctx(state, |thread, style, completions| {
        let accepted = kerm_tui::accept_ghost_completion(
            &mut thread.composer,
            style,
            completions,
            thread.completion_visibility,
        );
        if accepted {
            thread.inline_cycle.clear();
        }
        accepted
    })
}

/// Inserts pasted text into the thread composer (or attaches a dropped local file).
pub(super) fn handle_thread_paste(state: &mut AppState, text: &str) {
    if let Some(path) = parse_dropped_file_path(text) {
        attach_local_path(state, path, true);
        return;
    }
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.inline_cycle.clear();
        thread.completion_visibility = CompletionVisibility::Visible;
        kerm_tui::apply_composer_paste(&mut thread.composer, text);
    }
}

pub(super) fn handle_thread_composer_escape(state: &mut AppState) -> Vec<Effect> {
    let has_visible_completions = state
        .thread
        .as_deref()
        .is_some_and(|t| t.completion_visibility == CompletionVisibility::Visible)
        && !state.thread_completions().is_empty();
    if has_visible_completions {
        if let Some(thread) = state.thread.as_deref_mut() {
            thread.completion_visibility = CompletionVisibility::Dismissed;
            thread.inline_cycle.clear();
        }
        return Vec::new();
    }
    if state.is_editing_in(true) {
        state.exit_edit_mode(true);
        return Vec::new();
    }
    let cleared_attachments = state
        .thread
        .as_deref_mut()
        .is_some_and(|t| !std::mem::take(&mut t.session.pending_attachments).is_empty());
    if cleared_attachments {
        state.set_info(rust_i18n::t!("attach.cleared").into_owned());
        return Vec::new();
    }
    let has_text = state
        .thread
        .as_deref()
        .is_some_and(|t| !t.composer.lines().join("\n").is_empty());
    if has_text {
        state.clear_thread_composer();
        sync_thread_draft(state)
    } else {
        close_thread_with_draft_sync(state)
    }
}

fn insert_thread_newline(state: &mut AppState) {
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.inline_cycle.clear();
        thread.completion_visibility = CompletionVisibility::Visible;
        thread.composer.insert_newline();
    }
}

fn submit_thread_composer(state: &mut AppState) -> Vec<Effect> {
    let (Some(subdomain), Some(sender_user_id)) = (
        state.active_server().map(|s| s.name.clone()),
        state.me.as_ref().map(|m| m.id),
    ) else {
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
    if let Some(effects) = try_submit_thread_edit_or_drop(state, &message) {
        return effects;
    }
    if state
        .thread
        .as_deref()
        .is_some_and(|t| t.session.in_flight_reply.is_some())
    {
        return Vec::new();
    }
    let attachments = state.thread.as_deref_mut().map_or_default(|t| {
        t.session.in_flight_reply = Some(InFlightThreadReply {
            message: message.clone(),
            attachments: t.session.pending_attachments.clone(),
        });
        t.session.pending_attachments.clone()
    });
    let draft_policy = DraftClearPolicy::IfUnchanged(
        state
            .draft_message(channel_id, Some(root_post_id))
            .map(str::to_owned),
    );
    state.clear_banner();
    vec![build_thread_send_effect(
        generation,
        (subdomain, sender_user_id),
        (channel_id, root_post_id),
        (message, draft_policy),
        attachments,
    )]
}

fn try_submit_thread_edit_or_drop(state: &mut AppState, message: &str) -> Option<Vec<Effect>> {
    if let Some(effects) = try_submit_active_edit(state, true, message) {
        return Some(effects);
    }
    let path = parse_dropped_file_path(message)?;
    state.clear_thread_composer();
    attach_local_path(state, path, true);
    Some(Vec::new())
}

fn build_thread_send_effect(
    generation: u64,
    (subdomain, sender_user_id): (kerm_chat_api::Subdomain, Uuid),
    (channel_id, root_post_id): (Uuid, Uuid),
    (message, draft_policy): (String, DraftClearPolicy),
    attachments: Vec<PendingAttachment>,
) -> Effect {
    if attachments.is_empty() {
        Effect::Post(PostEffect::SendThreadReply(ThreadReplyParams {
            generation,
            subdomain,
            sender_user_id,
            channel_id,
            root_post_id,
            message,
            draft_policy,
        }))
    } else {
        Effect::Post(PostEffect::SendMessageWithAttachments(
            SendAttachmentsParams {
                generation,
                subdomain,
                sender_user_id: Some(sender_user_id),
                channel_id,
                root_post_id: Some(root_post_id),
                message,
                attachments,
                draft_policy,
            },
        ))
    }
}

fn read_thread_draft(state: &AppState) -> Option<(Uuid, Uuid, String, bool)> {
    state.thread.as_deref().map(|t| {
        (
            t.session.channel_id,
            t.session.root_post_id,
            t.composer.lines().join("\n").trim().to_owned(),
            !t.session.pending_attachments.is_empty(),
        )
    })
}
