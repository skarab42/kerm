//! Cross-platform mouse hit-testing for pane focus, channel selection, scrolling, and modals.

mod overlay;

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use kerm_tui::hit_list_row;
use ratatui::layout::Position;

use self::overlay::handle_overlay_mouse;
use super::{
    Effect, SessionEffect,
    drafts::{close_thread_with_draft_sync, open_draft_entry},
    input::maybe_prefetch_older_posts,
    messages_input::after_scroll_down,
    thread::maybe_prefetch_older_thread_posts,
    threads_view::{
        maybe_prefetch_more_threads, open_selected_thread_in_view, open_threads_view,
        switch_threads_filter,
    },
    workspace::open_channel_by_id,
};
use crate::state::{
    AppState, FocusPane, LayoutRegions, Overlay, Screen, SidebarRow, ThreadsFilter,
};

/// Number of rendered lines scrolled per mouse wheel notch over the message stream.
const MOUSE_SCROLL_LINES: u16 = 3;

pub(super) fn handle_mouse(state: &mut AppState, event: MouseEvent) -> Vec<Effect> {
    if !matches!(state.screen, Screen::Chat) {
        return Vec::new();
    }

    let pos = Position::new(event.column, event.row);
    if state.overlay != Overlay::None {
        return handle_overlay_mouse(state, event.kind, pos);
    }

    match event.kind {
        MouseEventKind::Down(MouseButton::Left) => handle_chat_click(state, pos),
        MouseEventKind::ScrollUp => handle_chat_scroll(state, pos, true),
        MouseEventKind::ScrollDown => handle_chat_scroll(state, pos, false),
        _ => Vec::new(),
    }
}

fn handle_chat_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let regions = state.layout.get();
    if regions.thread_close_btn.contains(pos) {
        return close_thread_with_draft_sync(state);
    }
    if regions.sidebar_list.contains(pos) {
        return handle_sidebar_click(state, pos);
    }
    if let Some(effects) = handle_threads_view_click(state, regions, pos) {
        return effects;
    }
    if regions.sidebar.contains(pos) {
        set_focus(state, FocusPane::Sidebar);
    } else if regions.messages.contains(pos) {
        set_focus(state, FocusPane::Messages);
        if regions.messages_stream.contains(pos) {
            state.select_post_at_screen_row(pos.y);
        }
    } else if regions.composer.contains(pos) {
        set_focus(state, FocusPane::Composer);
    } else if regions.thread_composer.contains(pos) {
        set_focus(state, FocusPane::ThreadComposer);
    } else if regions.thread_area.contains(pos) {
        set_focus(state, FocusPane::ThreadMessages);
        if regions.thread_stream.contains(pos) {
            state.select_thread_post_at_screen_row(pos.y);
        }
    }
    Vec::new()
}

fn handle_threads_view_click(
    state: &mut AppState,
    regions: LayoutRegions,
    pos: Position,
) -> Option<Vec<Effect>> {
    if regions.threads_tab_all.contains(pos) {
        set_focus(state, FocusPane::ThreadsList);
        return Some(switch_threads_filter(state, ThreadsFilter::All));
    }
    if regions.threads_tab_unread.contains(pos) {
        set_focus(state, FocusPane::ThreadsList);
        return Some(switch_threads_filter(state, ThreadsFilter::Unread));
    }
    if regions.threads_list.contains(pos) {
        set_focus(state, FocusPane::ThreadsList);
        let idx = regions.threads_list_offset
            + usize::from(pos.y.saturating_sub(regions.threads_list.y)) / 2;
        if idx < state.threads_view.inbox.threads.len() {
            state.threads_view.selected_index = idx;
            return Some(open_selected_thread_in_view(state));
        }
        return Some(Vec::new());
    }
    None
}

fn handle_sidebar_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    let regions = state.layout.get();
    if let Some(visual_idx) = hit_list_row(
        regions.sidebar_list,
        regions.sidebar_offset,
        crate::ui::sidebar_visual_len(&state.sidebar_rows),
        pos,
    ) {
        let Some(row_idx) = crate::ui::sidebar_logical_index(&state.sidebar_rows, visual_idx)
        else {
            set_focus(state, FocusPane::Sidebar);
            return Vec::new();
        };
        match state.sidebar_rows.get(row_idx).cloned() {
            Some(SidebarRow::Header(header)) => {
                set_focus(state, FocusPane::Sidebar);
                return state
                    .toggle_sidebar_section(&header.id)
                    .map_or_default(|saved| {
                        vec![Effect::Session(SessionEffect::SaveCollapsedSections(saved))]
                    });
            }
            Some(SidebarRow::Channel(entry)) => {
                set_focus(state, FocusPane::Composer);
                return open_channel_by_id(state, entry.channel.id);
            }
            Some(SidebarRow::Draft(entry)) => {
                state.selected_row = row_idx;
                return open_draft_entry(state, &entry);
            }
            Some(SidebarRow::ThreadsView) => {
                state.selected_row = row_idx;
                return open_threads_view(state, None);
            }
            None => {}
        }
    }
    set_focus(state, FocusPane::Sidebar);
    Vec::new()
}

fn handle_chat_scroll(state: &mut AppState, pos: Position, scroll_up: bool) -> Vec<Effect> {
    let regions = state.layout.get();
    if regions.messages.contains(pos) {
        if scroll_up {
            state.stream.scroll_up(MOUSE_SCROLL_LINES);
            return maybe_prefetch_older_posts(state);
        }
        state.stream.scroll_down(MOUSE_SCROLL_LINES);
        return after_scroll_down(state);
    }
    if regions.thread_stream.contains(pos) {
        if scroll_up {
            state.scroll_thread_up(MOUSE_SCROLL_LINES);
            return maybe_prefetch_older_thread_posts(state);
        }
        state.scroll_thread_down(MOUSE_SCROLL_LINES);
        return Vec::new();
    }
    if regions.threads_list.contains(pos) {
        let delta = if scroll_up { -1 } else { 1 };
        state.threads_view.move_selection(delta);
        return if scroll_up {
            Vec::new()
        } else {
            maybe_prefetch_more_threads(state)
        };
    }
    if regions.sidebar.contains(pos) {
        state.move_sidebar(if scroll_up { -1 } else { 1 });
    }
    Vec::new()
}

fn set_focus(state: &mut AppState, pane: FocusPane) {
    state.focus = pane;
    state.sync_composer_focus();
}
