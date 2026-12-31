//! Message stream keyboard navigation, post actions (edit/delete/react), and pagination prefetch.

mod pagination;

use kerm_tui::{ChordEventExt, DispatchOutcome, event::KeyEvent};

pub(super) use self::pagination::{
    after_scroll_down, handle_paged_posts_failed, jump_to_live_bottom, maybe_prefetch_older_posts,
};
use super::{
    Effect,
    ack::{acknowledge_selected_post, view_acknowledgements_selected_post},
    channel_preview::{guard_preview_mutation, is_preview_blocked_message_action},
    composer_input::enter_edit_mode,
    edit_history::open_edit_history_for_selected_post,
    focus::{focus_contextual_composer, focus_pane},
    forward_modal::open_forward_modal_for_selected_post,
    info_card::open_info_card_for_selected_post,
    jump::jump_to_selected_permalink,
    media::{open_selected_media, preview_selected_media, save_selected_media},
    move_thread_modal::open_move_thread_modal_for_selected_post,
    post_actions::{
        copy_selected_post_code, copy_selected_post_id, copy_selected_post_permalink,
        copy_selected_post_text, mark_selected_post_unread, toggle_pin_selected_post,
        toggle_selected_transcript,
    },
    reactions::open_reaction_picker_for_selected_post,
    remind_picker::open_remind_picker_for_selected_post,
    search::{open_search_modal, toggle_bookmark_selected_post},
    thread::open_selected_post_thread,
};
use crate::{
    keymap::ChatMessagesAction,
    state::{AppState, DeleteConfirmState, FocusPane, MessageStreamState, Overlay},
};

/// Number of columns scrolled per horizontal scroll action (`Shift+←/→`, `H/L`, or scrollbar arrow).
pub(super) const HORIZONTAL_SCROLL_STEP: i16 = 6;

pub(super) fn handle_messages_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let DispatchOutcome::Matched(action) = state
        .keymap
        .common
        .chord
        .dispatch_key(&state.keymap.messages, key)
    else {
        return Vec::new();
    };
    let page_step = MessageStreamState::page_step(state.layout.get().messages_stream.height);
    let half_step = (page_step / 2).max(1);
    match action {
        ChatMessagesAction::MoveUp => {
            state.move_selected_post(-1);
            state.ensure_selected_post_visible();
            maybe_prefetch_older_posts(state)
        }
        ChatMessagesAction::MoveDown => {
            state.move_selected_post(1);
            state.ensure_selected_post_visible();
            after_scroll_down(state)
        }
        ChatMessagesAction::PageUp => scroll_messages(state, page_step, true),
        ChatMessagesAction::PageDown => scroll_messages(state, page_step, false),
        ChatMessagesAction::HalfPageUp => scroll_messages(state, half_step, true),
        ChatMessagesAction::HalfPageDown => scroll_messages(state, half_step, false),
        ChatMessagesAction::JumpTop => {
            state.stream.scroll_to_top();
            maybe_prefetch_older_posts(state)
        }
        ChatMessagesAction::JumpBottom => jump_to_live_bottom(state),
        ChatMessagesAction::Confirm | ChatMessagesAction::OpenThread => {
            open_selected_post_thread(state)
        }
        ChatMessagesAction::SearchLocal => open_search_modal(state, None),
        other => handle_messages_post_action(state, other),
    }
}

fn scroll_messages(state: &mut AppState, lines: u16, up: bool) -> Vec<Effect> {
    if up {
        state.stream.scroll_up(lines);
        maybe_prefetch_older_posts(state)
    } else {
        state.stream.scroll_down(lines);
        after_scroll_down(state)
    }
}

fn handle_messages_post_action(state: &mut AppState, action: ChatMessagesAction) -> Vec<Effect> {
    if is_preview_blocked_message_action(action) && guard_preview_mutation(state) {
        return Vec::new();
    }
    match action {
        ChatMessagesAction::Edit => begin_edit_selected_post(state, false),
        ChatMessagesAction::EditHistory => open_edit_history_for_selected_post(state, false),
        ChatMessagesAction::JumpPermalink => jump_to_selected_permalink(state, false),
        ChatMessagesAction::Copy => copy_selected_post_text(state, false),
        ChatMessagesAction::CopyCode => copy_selected_post_code(state, false),
        ChatMessagesAction::CopyPermalink => copy_selected_post_permalink(state, false),
        ChatMessagesAction::CopyPostId => copy_selected_post_id(state, false),
        ChatMessagesAction::MarkUnread => mark_selected_post_unread(state, false),
        ChatMessagesAction::Bookmark => toggle_bookmark_selected_post(state, false),
        ChatMessagesAction::PinPost => toggle_pin_selected_post(state, false, false),
        ChatMessagesAction::AcknowledgePost => acknowledge_selected_post(state, false),
        ChatMessagesAction::ViewAcknowledgements => {
            view_acknowledgements_selected_post(state, false)
        }
        ChatMessagesAction::PreviewMedia => preview_selected_media(state, false),
        ChatMessagesAction::OpenMedia => open_selected_media(state, false),
        ChatMessagesAction::SaveMedia => save_selected_media(state, false),
        ChatMessagesAction::ToggleTranscript => {
            toggle_selected_transcript(state, false);
            Vec::new()
        }
        ChatMessagesAction::MoveLeft => focus_pane(state, FocusPane::Sidebar),
        ChatMessagesAction::MoveRight if state.thread.is_some() => {
            focus_pane(state, FocusPane::ThreadMessages)
        }
        ChatMessagesAction::ScrollLeft => {
            scroll_selected_post_horizontal(state, false, -HORIZONTAL_SCROLL_STEP);
            Vec::new()
        }
        ChatMessagesAction::ScrollRight => {
            scroll_selected_post_horizontal(state, false, HORIZONTAL_SCROLL_STEP);
            Vec::new()
        }
        ChatMessagesAction::FocusComposer => focus_contextual_composer(state),
        ChatMessagesAction::OpenHelp
        | ChatMessagesAction::Delete
        | ChatMessagesAction::React
        | ChatMessagesAction::Remind
        | ChatMessagesAction::ForwardPost
        | ChatMessagesAction::MoveThread
        | ChatMessagesAction::ViewInfoCard => {
            open_messages_overlay_action(state, action);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn open_messages_overlay_action(state: &mut AppState, action: ChatMessagesAction) {
    match action {
        ChatMessagesAction::OpenHelp => state.open_overlay(Overlay::Help),
        ChatMessagesAction::Delete => open_delete_confirm_for_selected_post(state, false),
        ChatMessagesAction::React => open_reaction_picker_for_selected_post(state, false),
        ChatMessagesAction::Remind => open_remind_picker_for_selected_post(state, false),
        ChatMessagesAction::ForwardPost => open_forward_modal_for_selected_post(state, false),
        ChatMessagesAction::MoveThread => open_move_thread_modal_for_selected_post(state, false),
        ChatMessagesAction::ViewInfoCard => open_info_card_for_selected_post(state, false),
        _ => {}
    }
}

/// Horizontally scrolls the currently selected post in the channel or thread stream by `delta`.
pub(super) fn scroll_selected_post_horizontal(state: &mut AppState, in_thread: bool, delta: i16) {
    let stream = if in_thread {
        let Some(thread) = state.thread.as_deref_mut() else {
            return;
        };
        &mut thread.stream
    } else {
        &mut state.stream
    };
    if let Some(post_id) = stream.selected_post_id {
        stream.scroll_post_horizontal(post_id, delta);
    }
}

/// Enters edit mode for the selected post in the channel or thread stream if owned by `me`.
pub(super) fn begin_edit_selected_post(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some(selected) = state.selected_post(in_thread) else {
        return Vec::new();
    };
    if selected.is_ephemeral() {
        state.set_info(state.ephemeral_action_unsupported_notice());
        return Vec::new();
    }
    let Some(post) = state
        .me
        .as_ref()
        .and_then(|me| state.stream_ref(in_thread)?.selected_own_post(me.id))
    else {
        state.set_error(rust_i18n::t!("messages.edit_not_owner").into_owned());
        return Vec::new();
    };
    let (id, ch_id, body) = (post.id, post.channel_id, post.message.clone());
    enter_edit_mode(state, id, ch_id, &body, in_thread)
}

/// Dismisses an ephemeral post locally, or opens delete confirmation for a post owned by `me`.
pub(super) fn open_delete_confirm_for_selected_post(state: &mut AppState, in_thread: bool) {
    let Some(selected) = state.selected_post(in_thread) else {
        return;
    };
    if selected.is_ephemeral() {
        let post_id = selected.id;
        if in_thread {
            if let Some(thread) = state.thread.as_deref_mut() {
                thread.stream.remove_post(post_id);
            }
        } else {
            state.stream.remove_post(post_id);
        }
        return;
    }
    let Some(post) = state
        .me
        .as_ref()
        .and_then(|me| state.stream_ref(in_thread)?.selected_own_post(me.id))
    else {
        state.set_error(rust_i18n::t!("messages.delete_not_owner").into_owned());
        return;
    };
    let raw_preview = if post.message.trim().is_empty() {
        post.fallback_summary().unwrap_or_default()
    } else {
        post.message.clone()
    };
    let preview = kerm_tui::format_inline_text(&raw_preview);
    state.open_overlay(Overlay::DeleteConfirm(DeleteConfirmState {
        post_id: post.id,
        channel_id: post.channel_id,
        preview,
    }));
}
