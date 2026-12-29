//! Thread composer keyboard, paste, and reply/edit submission handlers.

use kerm_chat_core::attachments::{PendingAttachment, parse_dropped_file_path};
use kerm_tui::{
    CommonNavAction, CompletionVisibility, ComposerContext, ComposerStyle, DispatchOutcome,
    event::KeyEvent, is_bare_printable_char,
};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    DraftClearPolicy, Effect, PostEffect, SendAttachmentsParams,
    attach::{attach_local_path, clipboard_read_effect},
    composer_format::dispatch_composer_key,
    composer_input::begin_edit_latest_own_post,
    composer_submit::submit_composer,
    drafts::{close_thread_with_draft_sync, sync_thread_draft},
    mention_search::{cancel_mention_search_effect, sync_mention_search_effect},
    params::ThreadReplyParams,
};
use crate::{
    keymap::ChatComposerAction,
    state::{AppState, InFlightThreadReply, MessageStreamState},
};

/// Handles keyboard input when `FocusPane::ThreadComposer` is active.
pub(super) fn handle_thread_composer_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let (on_act, on_fb) = (
        handle_thread_composer_action,
        handle_thread_composer_fallback,
    );
    dispatch_composer_key(state, true, key, on_act, on_fb)
}

fn handle_thread_composer_action(
    state: &mut AppState,
    action: ChatComposerAction,
    key: KeyEvent,
) -> Vec<Effect> {
    match action {
        ChatComposerAction::ClearInput => {
            state.clear_thread_composer();
            let mut effects = sync_thread_draft(state);
            effects.extend(cancel_mention_search_effect(state));
            effects
        }
        ChatComposerAction::PasteAttachment => clipboard_read_effect(state, true),
        ChatComposerAction::ScheduleMessage => {
            super::schedule_modal::open_schedule_modal_from_composer(state, true)
        }
        ChatComposerAction::MessagePriority => {
            super::priority::open_priority_picker_from_composer(state, true)
        }
        ChatComposerAction::Newline => {
            insert_thread_newline(state);
            cancel_mention_search_effect(state).into_iter().collect()
        }
        ChatComposerAction::Send => {
            if let Some(thread) = state.thread.as_deref_mut() {
                thread.inline_cycle.clear();
            }
            let mut effects = submit_composer(state, true);
            effects.extend(cancel_mention_search_effect(state));
            effects
        }
        ChatComposerAction::EditLastPost if !state.is_editing_in(true) => {
            begin_edit_latest_own_post(state, true)
        }
        ChatComposerAction::HistoryPrev => handle_thread_composer_history(state, true, key),
        ChatComposerAction::HistoryNext => handle_thread_composer_history(state, false, key),
        ChatComposerAction::EditLastPost
        | ChatComposerAction::FormatBold
        | ChatComposerAction::FormatItalic
        | ChatComposerAction::FormatLink
        | ChatComposerAction::FormatCode
        | ChatComposerAction::FormatStrikethrough
        | ChatComposerAction::FormatOrderedList
        | ChatComposerAction::FormatUnorderedList
        | ChatComposerAction::FormatBlockquote
        | ChatComposerAction::ToggleMarkdownPreview => Vec::new(),
    }
}

fn with_thread_composer_ctx<R>(
    state: &mut AppState,
    f: impl FnOnce(&mut ComposerContext<'_, '_>) -> R,
) -> Option<R> {
    let placeholder = state.thread_composer_placeholder();
    let focused = state.is_thread_composer_focused();
    let theme = &state.theme;
    let thread = state.thread.as_deref_mut()?;
    let style = ComposerStyle::new(theme, &placeholder, focused);
    let mut ctx = ComposerContext::new(
        &mut thread.composer,
        &mut thread.input_history,
        &mut thread.completion_visibility,
        style,
    );
    Some(f(&mut ctx))
}

fn handle_thread_composer_history(state: &mut AppState, older: bool, key: KeyEvent) -> Vec<Effect> {
    if with_thread_composer_ctx(state, |ctx| kerm_tui::step_composer_history(ctx, older))
        .unwrap_or(false)
    {
        if let Some(thread) = state.thread.as_deref_mut() {
            thread.inline_cycle.clear();
        }
        return sync_mention_search_effect(state, true)
            .into_iter()
            .collect();
    }
    handle_thread_composer_fallback(state, key)
}

fn handle_thread_composer_fallback(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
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
    let completions = state.completions_for(true);
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.inline_cycle.clear();
    }
    let mut effects = if with_thread_composer_ctx(state, |ctx| {
        kerm_tui::apply_composer_fallback_key(ctx, &completions, key)
    })
    .unwrap_or(false)
    {
        super::composer_input::maybe_emit_typing(state, key, true)
    } else {
        Vec::new()
    };
    effects.extend(sync_mention_search_effect(state, true));
    effects
}

/// Inserts pasted text into the thread composer (or attaches a dropped local file).
pub(super) fn handle_thread_paste(state: &mut AppState, text: &str) -> Vec<Effect> {
    if let Some(path) = parse_dropped_file_path(text) {
        attach_local_path(state, path, true);
        return cancel_mention_search_effect(state).into_iter().collect();
    }
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.inline_cycle.clear();
        thread.input_history.reset_navigation();
        thread.completion_visibility = CompletionVisibility::Visible;
        kerm_tui::apply_composer_paste(&mut thread.composer, text);
    }
    sync_mention_search_effect(state, true)
        .into_iter()
        .collect()
}

pub(super) fn handle_thread_composer_escape(state: &mut AppState) -> Vec<Effect> {
    let has_visible_completions = state
        .thread
        .as_deref()
        .is_some_and(|t| t.completion_visibility == CompletionVisibility::Visible)
        && !state.completions_for(true).is_empty();
    if has_visible_completions {
        if let Some(thread) = state.thread.as_deref_mut() {
            thread.completion_visibility = CompletionVisibility::Dismissed;
            thread.inline_cycle.clear();
        }
        return cancel_mention_search_effect(state).into_iter().collect();
    }
    if state
        .thread
        .as_deref_mut()
        .is_some_and(|t| std::mem::replace(&mut t.composer_preview, false))
    {
        return Vec::new();
    }
    if state.is_editing_in(true) {
        state.exit_edit_mode(true);
        return cancel_mention_search_effect(state).into_iter().collect();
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
    let mut effects = if has_text {
        state.clear_thread_composer();
        sync_thread_draft(state)
    } else {
        close_thread_with_draft_sync(state)
    };
    effects.extend(cancel_mention_search_effect(state));
    effects
}

fn insert_thread_newline(state: &mut AppState) {
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.inline_cycle.clear();
        thread.input_history.reset_navigation();
        thread.completion_visibility = CompletionVisibility::Visible;
        thread.composer.insert_newline();
    }
}

/// Sends a reply to the open thread, guarding against duplicate in-flight submissions.
pub(super) fn send_thread_reply(
    state: &mut AppState,
    (channel_id, root_post_id): (Uuid, Uuid),
    message: String,
    composer_snapshot: String,
    clears_draft: bool,
) -> Vec<Effect> {
    if state.is_channel_deactivated_dm(channel_id) {
        state.set_error(t!("composer.deactivated_dm_blocked").into_owned());
        return Vec::new();
    }
    if !super::composer_submit::ensure_post_length_within_limit(state, &message) {
        return Vec::new();
    }
    let (Some(subdomain), Some(sender_user_id)) = (
        state.active_server().map(|s| s.name.clone()),
        state.me.as_ref().map(|m| m.id),
    ) else {
        return Vec::new();
    };
    if state
        .thread
        .as_deref()
        .is_some_and(|t| t.session.in_flight_reply.is_some())
    {
        return Vec::new();
    }
    let attachments = state.thread.as_deref_mut().map_or_default(|t| {
        if clears_draft && !composer_snapshot.trim().is_empty() {
            t.input_history.push(composer_snapshot.clone());
        }
        t.session.in_flight_reply = Some(InFlightThreadReply {
            message: composer_snapshot,
            attachments: t.session.pending_attachments.clone(),
        });
        t.session.pending_attachments.clone()
    });
    let draft_policy = if clears_draft {
        DraftClearPolicy::IfUnchanged(
            state
                .draft_message(channel_id, Some(root_post_id))
                .map(str::to_owned),
        )
    } else {
        DraftClearPolicy::Keep
    };
    state.clear_banner();
    vec![build_thread_send_effect(
        state.workspace_generation,
        (subdomain, sender_user_id),
        (channel_id, root_post_id),
        (message, draft_policy),
        attachments,
    )]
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
                priority: None,
                draft_policy,
            },
        ))
    }
}
