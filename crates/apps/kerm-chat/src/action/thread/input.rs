//! Keyboard input handling for `FocusPane::ThreadMessages`.

use kerm_tui::{ChordEventExt, DispatchOutcome, event::KeyEvent};

use super::maybe_prefetch_older_thread_posts;
use crate::{
    action::{
        Effect,
        ack::{acknowledge_selected_post, view_acknowledgements_selected_post},
        channel_preview::{guard_preview_mutation, is_preview_blocked_message_action},
        drafts::close_thread_with_draft_sync,
        edit_history::open_edit_history_for_selected_post,
        focus::focus_pane,
        forward_modal::open_forward_modal_for_selected_post,
        info_card::open_info_card_for_selected_post,
        jump::jump_to_selected_permalink,
        media::{open_selected_media, preview_selected_media, save_selected_media},
        messages_input::{
            HORIZONTAL_SCROLL_STEP, begin_edit_selected_post,
            open_delete_confirm_for_selected_post, scroll_selected_post_horizontal,
        },
        move_thread_modal::open_move_thread_modal_for_selected_post,
        post_actions::{
            copy_selected_post_code, copy_selected_post_id, copy_selected_post_permalink,
            copy_selected_post_text, mark_selected_post_unread, toggle_pin_selected_post,
            toggle_selected_transcript,
        },
        reactions::open_reaction_picker_for_selected_post,
        remind_picker::open_remind_picker_for_selected_post,
        search::{open_search_modal, toggle_bookmark_selected_post},
    },
    keymap::ChatMessagesAction,
    state::{AppState, FocusPane, MainView, MessageStreamState, Overlay},
};

/// Dismisses thread selection or closes the open thread when `Dismiss` (`Esc`) is pressed.
pub(in crate::action) fn handle_thread_messages_dismiss(state: &mut AppState) -> Vec<Effect> {
    if state
        .thread
        .as_deref_mut()
        .is_none_or(|t| t.stream.selected_post_id.take().is_none())
    {
        return close_thread_with_draft_sync(state);
    }
    Vec::new()
}

/// Handles keyboard input when `FocusPane::ThreadMessages` is active.
pub(in crate::action) fn handle_thread_messages_key(
    state: &mut AppState,
    key: KeyEvent,
) -> Vec<Effect> {
    let km = &mut state.keymap;
    let DispatchOutcome::Matched(action) = km.common.chord.dispatch_key(&km.messages, key) else {
        return Vec::new();
    };
    let page = MessageStreamState::page_step(state.layout.get().thread_stream.height);
    let half = (page / 2).max(1);
    match action {
        ChatMessagesAction::MoveUp => {
            state.move_selected_thread_post(-1);
            maybe_prefetch_older_thread_posts(state)
        }
        ChatMessagesAction::MoveDown => {
            state.move_selected_thread_post(1);
            Vec::new()
        }
        ChatMessagesAction::PageUp => scroll_thread_up_and_prefetch(state, page),
        ChatMessagesAction::PageDown => {
            state.scroll_thread_down(page);
            Vec::new()
        }
        ChatMessagesAction::HalfPageUp => scroll_thread_up_and_prefetch(state, half),
        ChatMessagesAction::HalfPageDown => {
            state.scroll_thread_down(half);
            Vec::new()
        }
        ChatMessagesAction::JumpTop => {
            state.scroll_thread_to_top();
            maybe_prefetch_older_thread_posts(state)
        }
        ChatMessagesAction::JumpBottom => {
            state.scroll_thread_to_bottom();
            Vec::new()
        }
        ChatMessagesAction::Confirm | ChatMessagesAction::FocusComposer => {
            focus_pane(state, FocusPane::ThreadComposer)
        }
        ChatMessagesAction::OpenThread => close_thread_with_draft_sync(state),
        ChatMessagesAction::SearchLocal => open_search_modal(state, None),
        ChatMessagesAction::OpenHelp => {
            state.open_overlay(Overlay::Help);
            Vec::new()
        }
        other if state.is_thread_previewing() && is_preview_blocked_message_action(other) => {
            let _ = guard_preview_mutation(state);
            Vec::new()
        }
        other => handle_thread_post_action(state, other),
    }
}

fn scroll_thread_up_and_prefetch(state: &mut AppState, lines: u16) -> Vec<Effect> {
    state.scroll_thread_up(lines);
    maybe_prefetch_older_thread_posts(state)
}

fn handle_thread_post_action(state: &mut AppState, action: ChatMessagesAction) -> Vec<Effect> {
    match action {
        ChatMessagesAction::MoveLeft => {
            state.focus = if state.is_narrow_thread_only() {
                FocusPane::Sidebar
            } else if state.main_view == MainView::Threads {
                FocusPane::ThreadsList
            } else {
                FocusPane::Messages
            };
            state.sync_composer_focus();
            Vec::new()
        }
        ChatMessagesAction::ScrollLeft => {
            scroll_selected_post_horizontal(state, true, -HORIZONTAL_SCROLL_STEP);
            Vec::new()
        }
        ChatMessagesAction::ScrollRight => {
            scroll_selected_post_horizontal(state, true, HORIZONTAL_SCROLL_STEP);
            Vec::new()
        }
        ChatMessagesAction::Edit => begin_edit_selected_post(state, true),
        ChatMessagesAction::EditHistory => open_edit_history_for_selected_post(state, true),
        ChatMessagesAction::JumpPermalink => jump_to_selected_permalink(state, true),
        ChatMessagesAction::Copy => copy_selected_post_text(state, true),
        ChatMessagesAction::CopyCode => copy_selected_post_code(state, true),
        ChatMessagesAction::CopyPermalink => copy_selected_post_permalink(state, true),
        ChatMessagesAction::CopyPostId => copy_selected_post_id(state, true),
        ChatMessagesAction::MarkUnread => mark_selected_post_unread(state, true),
        ChatMessagesAction::Bookmark => toggle_bookmark_selected_post(state, true),
        ChatMessagesAction::PinPost => toggle_pin_selected_post(state, true, false),
        ChatMessagesAction::AcknowledgePost => acknowledge_selected_post(state, true),
        ChatMessagesAction::ViewAcknowledgements => {
            view_acknowledgements_selected_post(state, true)
        }
        ChatMessagesAction::PreviewMedia => preview_selected_media(state, true),
        ChatMessagesAction::OpenMedia => open_selected_media(state, true),
        ChatMessagesAction::SaveMedia => save_selected_media(state, true),
        ChatMessagesAction::ToggleTranscript
        | ChatMessagesAction::Delete
        | ChatMessagesAction::React
        | ChatMessagesAction::Remind
        | ChatMessagesAction::ForwardPost
        | ChatMessagesAction::MoveThread
        | ChatMessagesAction::ViewInfoCard => {
            open_thread_overlay_action(state, action);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn open_thread_overlay_action(state: &mut AppState, action: ChatMessagesAction) {
    match action {
        ChatMessagesAction::ToggleTranscript => toggle_selected_transcript(state, true),
        ChatMessagesAction::Delete => open_delete_confirm_for_selected_post(state, true),
        ChatMessagesAction::React => open_reaction_picker_for_selected_post(state, true),
        ChatMessagesAction::Remind => open_remind_picker_for_selected_post(state, true),
        ChatMessagesAction::ForwardPost => open_forward_modal_for_selected_post(state, true),
        ChatMessagesAction::MoveThread => open_move_thread_modal_for_selected_post(state, true),
        ChatMessagesAction::ViewInfoCard => open_info_card_for_selected_post(state, true),
        _ => {}
    }
}
