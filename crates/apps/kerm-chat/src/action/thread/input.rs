//! Keyboard input handling for `FocusPane::ThreadMessages`.

use crossterm::event::{KeyCode, KeyEvent};

use super::maybe_prefetch_older_thread_posts;
use crate::{
    action::{
        Effect,
        drafts::close_thread_with_draft_sync,
        jump::jump_to_selected_permalink,
        media::{open_selected_media, preview_selected_media, save_selected_media},
        messages_input::{
            begin_edit_selected_post, copy_selected_post_text,
            open_delete_confirm_for_selected_post, open_reaction_picker_for_selected_post,
        },
        search::toggle_bookmark_selected_post,
    },
    state::{AppState, FocusPane, MessageStreamState},
};

/// Handles keyboard input when `FocusPane::ThreadMessages` is active.
pub(in crate::action) fn handle_thread_messages_key(
    state: &mut AppState,
    key: KeyEvent,
) -> Vec<Effect> {
    let page = MessageStreamState::page_step(state.layout.get().thread_stream.height);
    match key.code {
        KeyCode::Esc => {
            if state
                .thread
                .as_deref_mut()
                .is_none_or(|t| t.stream.selected_post_id.take().is_none())
            {
                return close_thread_with_draft_sync(state);
            }
            Vec::new()
        }
        KeyCode::Char('t') => close_thread_with_draft_sync(state),
        KeyCode::Up | KeyCode::Char('k') => {
            state.move_selected_thread_post(-1);
            maybe_prefetch_older_thread_posts(state)
        }
        KeyCode::PageUp => {
            state.scroll_thread_up(page);
            maybe_prefetch_older_thread_posts(state)
        }
        KeyCode::Char('e') => begin_edit_selected_post(state, true),
        KeyCode::Char('g') => jump_to_selected_permalink(state, true),
        KeyCode::Char('y') => copy_selected_post_text(state, true),
        KeyCode::Char('b') => toggle_bookmark_selected_post(state, true),
        KeyCode::Char('v') => preview_selected_media(state, true),
        KeyCode::Char('o') => open_selected_media(state, true),
        KeyCode::Char('s') => save_selected_media(state, true),
        other => {
            handle_thread_post_action(state, other, page);
            Vec::new()
        }
    }
}

fn handle_thread_post_action(state: &mut AppState, code: KeyCode, page: u16) {
    match code {
        KeyCode::Left | KeyCode::Char('h') => {
            state.focus = if state.is_narrow_thread_only() {
                FocusPane::Sidebar
            } else {
                FocusPane::Messages
            };
            state.sync_composer_focus();
        }
        KeyCode::Enter => {
            state.focus = FocusPane::ThreadComposer;
            state.sync_composer_focus();
        }
        KeyCode::Down | KeyCode::Char('j') => state.move_selected_thread_post(1),
        KeyCode::PageDown => state.scroll_thread_down(page),
        KeyCode::End | KeyCode::Char('G') => state.scroll_thread_to_bottom(),
        KeyCode::Char('d') => open_delete_confirm_for_selected_post(state, true),
        KeyCode::Char('r') => open_reaction_picker_for_selected_post(state, true),
        _ => {}
    }
}
