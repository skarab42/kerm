//! Direct, cyclic, and contextual pane focus transitions across the chat workspace.

use super::{
    Effect, composer_input::try_composer_tab_completion,
    thread_composer::try_thread_tab_completion, threads_view::leave_threads_view,
};
use crate::state::{AppState, FocusPane, MainView};

/// Moves focus to `pane` and synchronizes composer cursor styling and pending key chords.
pub(super) fn focus_pane(state: &mut AppState, pane: FocusPane) -> Vec<Effect> {
    state.focus = pane;
    state.sync_composer_focus();
    Vec::new()
}

/// Cycles focus with `Tab` / `Shift+Tab`, yielding first to inline completion inside composers.
pub(super) fn handle_focus_cycle(state: &mut AppState, reverse: bool) -> Vec<Effect> {
    let completed = match state.focus {
        FocusPane::Composer => try_composer_tab_completion(state, reverse),
        FocusPane::ThreadComposer => try_thread_tab_completion(state, reverse),
        _ => false,
    };
    if completed {
        return Vec::new();
    }
    if reverse {
        state.cycle_focus_reverse();
    } else {
        state.cycle_focus();
    }
    state.sync_composer_focus();
    Vec::new()
}

/// Focuses the primary content stream (`ThreadMessages` in narrow thread mode, `ThreadsList` in
/// the dedicated Threads view, otherwise `Messages`).
pub(super) fn focus_messages_pane(state: &mut AppState) -> Vec<Effect> {
    let target = if state.is_narrow_thread_only() {
        FocusPane::ThreadMessages
    } else if state.main_view == MainView::Threads {
        FocusPane::ThreadsList
    } else {
        FocusPane::Messages
    };
    focus_pane(state, target)
}

/// Focuses the main composer (`Alt+3`), adapting to narrow thread-only mode and the Threads view.
pub(super) fn focus_main_composer(state: &mut AppState) -> Vec<Effect> {
    if state.is_narrow_thread_only() {
        return focus_pane(state, FocusPane::ThreadComposer);
    }
    if state.main_view == MainView::Threads {
        return if state.active_channel_id.is_some() {
            leave_threads_view(state)
        } else {
            Vec::new()
        };
    }
    focus_pane(state, FocusPane::Composer)
}

/// Focuses a thread pane (`Alt+4` / `Alt+5`) when a thread is open; no-op otherwise.
pub(super) fn focus_thread_pane(state: &mut AppState, pane: FocusPane) -> Vec<Effect> {
    if state.thread.is_some() {
        focus_pane(state, pane)
    } else {
        Vec::new()
    }
}

/// Contextually jumps to the active composer (`i` from `Sidebar`, `Messages`, or `ThreadsList`).
pub(super) fn focus_contextual_composer(state: &mut AppState) -> Vec<Effect> {
    if state.is_narrow_thread_only() {
        return focus_pane(state, FocusPane::ThreadComposer);
    }
    if state.main_view == MainView::Threads {
        return if state.thread.is_some() {
            focus_pane(state, FocusPane::ThreadComposer)
        } else if state.active_channel_id.is_some() {
            leave_threads_view(state)
        } else {
            Vec::new()
        };
    }
    focus_pane(state, FocusPane::Composer)
}
