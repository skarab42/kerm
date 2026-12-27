//! Direct, cyclic, and contextual pane focus transitions across the chat workspace.

use super::{
    Effect, composer_input::try_tab_completion, drafts_view::leave_drafts_view,
    mention_search::cancel_mention_search_effect, sidebar_move::cancel_sidebar_move,
    threads_view::leave_threads_view,
};
use crate::state::{AppState, FocusPane, MainView};

/// Moves focus to `pane` and synchronizes composer cursor styling and pending key chords.
pub(super) fn focus_pane(state: &mut AppState, pane: FocusPane) -> Vec<Effect> {
    let mut effects = if pane == FocusPane::Sidebar {
        Vec::new()
    } else {
        cancel_sidebar_move(state)
    };
    state.focus = pane;
    state.sync_composer_focus();
    if !matches!(pane, FocusPane::Composer | FocusPane::ThreadComposer) {
        effects.extend(cancel_mention_search_effect(state));
    }
    effects
}

/// Cycles focus with `Tab` / `Shift+Tab`, yielding first to inline completion inside composers.
pub(super) fn handle_focus_cycle(state: &mut AppState, reverse: bool) -> Vec<Effect> {
    let completed = match state.focus {
        FocusPane::Composer => try_tab_completion(state, false, reverse),
        FocusPane::ThreadComposer => try_tab_completion(state, true, reverse),
        _ => false,
    };
    if completed {
        return Vec::new();
    }
    let mut effects = cancel_sidebar_move(state);
    if reverse {
        state.cycle_focus_reverse();
    } else {
        state.cycle_focus();
    }
    state.sync_composer_focus();
    if !matches!(state.focus, FocusPane::Composer | FocusPane::ThreadComposer) {
        effects.extend(cancel_mention_search_effect(state));
    }
    effects
}

/// Focuses the primary content stream (`ThreadMessages` in narrow thread mode, `ThreadsList` in
/// the dedicated Threads view, otherwise `Messages`).
pub(super) fn focus_messages_pane(state: &mut AppState) -> Vec<Effect> {
    let target = if state.main_view == MainView::Drafts {
        FocusPane::DraftsList
    } else if state.is_narrow_thread_only() {
        FocusPane::ThreadMessages
    } else if state.main_view == MainView::Threads {
        FocusPane::ThreadsList
    } else {
        FocusPane::Messages
    };
    focus_pane(state, target)
}

/// Focuses the main composer (`Alt+3`), adapting to narrow thread-only mode and Threads/Drafts views.
pub(super) fn focus_main_composer(state: &mut AppState) -> Vec<Effect> {
    focus_composer_adapting(state, false)
}

/// Focuses a thread pane (`Alt+4` / `Alt+5`) when a thread is open and visible; no-op otherwise.
pub(super) fn focus_thread_pane(state: &mut AppState, pane: FocusPane) -> Vec<Effect> {
    if state.thread.is_some() && state.main_view != MainView::Drafts {
        focus_pane(state, pane)
    } else {
        Vec::new()
    }
}

/// Contextually jumps to the active composer (`i` from `Sidebar`, `Messages`, or `ThreadsList`).
pub(super) fn focus_contextual_composer(state: &mut AppState) -> Vec<Effect> {
    focus_composer_adapting(state, true)
}

fn focus_composer_adapting(state: &mut AppState, prefer_open_thread: bool) -> Vec<Effect> {
    if state.main_view != MainView::Drafts && state.is_narrow_thread_only() {
        return focus_pane(state, FocusPane::ThreadComposer);
    }
    match state.main_view {
        MainView::Threads if prefer_open_thread && state.thread.is_some() => {
            focus_pane(state, FocusPane::ThreadComposer)
        }
        MainView::Threads if state.active_channel_id.is_some() => leave_threads_view(state),
        MainView::Drafts if state.active_channel_id.is_some() => leave_drafts_view(state),
        MainView::Threads | MainView::Drafts => Vec::new(),
        MainView::Channel => focus_pane(state, FocusPane::Composer),
    }
}
