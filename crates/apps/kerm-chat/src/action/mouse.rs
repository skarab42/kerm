//! Cross-platform mouse hit-testing for pane focus, channel selection, scrolling, and modals.

mod overlay;
mod overlay_chrome;

use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use kerm_tui::hit_list_row;
use ratatui::layout::{Position, Rect};

use self::overlay::handle_overlay_mouse;
use super::{
    Effect,
    drafts::close_thread_with_draft_sync,
    drafts_view::{confirm_selected_drafts_view_item, open_drafts_view, select_drafts_tab},
    input::maybe_prefetch_older_posts,
    messages_input::{HORIZONTAL_SCROLL_STEP, after_scroll_down},
    sidebar_move::cancel_sidebar_move,
    thread::maybe_prefetch_older_thread_posts,
    threads_view::{
        maybe_prefetch_more_threads, open_selected_thread_in_view, open_threads_view,
        switch_threads_filter,
    },
    workspace::open_channel_by_id,
};
use crate::state::{
    AppState, DraftsTab, FocusPane, InlineScrollbarHit, LayoutRegions, MessageStreamState, Overlay,
    Screen, SidebarRow, ThreadsFilter,
};

/// Number of rendered lines scrolled per mouse wheel notch over the message stream.
const MOUSE_SCROLL_LINES: u16 = 3;

pub(super) fn handle_mouse(state: &mut AppState, event: MouseEvent) -> Vec<Effect> {
    if !matches!(state.screen, Screen::Chat) {
        return Vec::new();
    }

    let pos = Position::new(event.column, event.row);
    if state.overlay != Overlay::None {
        return handle_overlay_mouse(state, event.kind, event.modifiers, pos);
    }

    let shift = event.modifiers.contains(KeyModifiers::SHIFT);
    match event.kind {
        MouseEventKind::Down(MouseButton::Left) => handle_chat_click(state, pos),
        MouseEventKind::ScrollLeft => {
            handle_chat_horizontal_scroll(state, pos, -HORIZONTAL_SCROLL_STEP);
            Vec::new()
        }
        MouseEventKind::ScrollRight => {
            handle_chat_horizontal_scroll(state, pos, HORIZONTAL_SCROLL_STEP);
            Vec::new()
        }
        MouseEventKind::ScrollUp if shift => {
            handle_chat_horizontal_scroll(state, pos, -HORIZONTAL_SCROLL_STEP);
            Vec::new()
        }
        MouseEventKind::ScrollDown if shift => {
            handle_chat_horizontal_scroll(state, pos, HORIZONTAL_SCROLL_STEP);
            Vec::new()
        }
        MouseEventKind::ScrollUp => handle_chat_scroll(state, pos, true),
        MouseEventKind::ScrollDown => handle_chat_scroll(state, pos, false),
        _ => Vec::new(),
    }
}

fn handle_chat_click(state: &mut AppState, pos: Position) -> Vec<Effect> {
    if state.sidebar_move.is_some() {
        return cancel_sidebar_move(state);
    }
    let regions = state.layout.get();
    if regions.thread_close_btn.contains(pos) {
        return close_thread_with_draft_sync(state);
    }
    if regions.sidebar_list.contains(pos) {
        return handle_sidebar_click(state, pos);
    }
    if let Some(effects) = handle_threads_view_click(state, &regions, pos) {
        return effects;
    }
    if let Some(effects) = handle_drafts_view_click(state, &regions, pos) {
        return effects;
    }
    if regions.sidebar.contains(pos) {
        set_focus(state, FocusPane::Sidebar);
        return Vec::new();
    }
    if regions.composer.contains(pos) || regions.thread_composer.contains(pos) {
        let is_main = regions.composer.contains(pos);
        let pane = if is_main {
            FocusPane::Composer
        } else {
            FocusPane::ThreadComposer
        };
        set_focus(state, pane);
        let previewing = if is_main {
            state.is_previewing_channel()
        } else {
            state.is_thread_previewing()
        };
        return if previewing {
            super::channel_preview::join_previewed_channel(state)
        } else {
            Vec::new()
        };
    }
    handle_stream_pane_click(state, &regions, pos);
    Vec::new()
}

fn handle_stream_pane_click(state: &mut AppState, regions: &LayoutRegions, pos: Position) {
    if regions.messages.contains(pos) {
        set_focus(state, FocusPane::Messages);
        if regions.messages_stream.contains(pos) {
            handle_stream_click(
                &mut state.stream,
                pos,
                regions.messages_stream,
                regions.stream_top_line,
            );
        }
    } else if regions.thread_area.contains(pos) {
        set_focus(state, FocusPane::ThreadMessages);
        if regions.thread_stream.contains(pos)
            && let Some(thread) = state.thread.as_deref_mut()
        {
            handle_stream_click(
                &mut thread.stream,
                pos,
                regions.thread_stream,
                regions.thread_stream_top_line,
            );
        }
    }
}

fn handle_threads_view_click(
    state: &mut AppState,
    regions: &LayoutRegions,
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

fn handle_drafts_view_click(
    state: &mut AppState,
    regions: &LayoutRegions,
    pos: Position,
) -> Option<Vec<Effect>> {
    if regions.drafts_tab_drafts.contains(pos) {
        set_focus(state, FocusPane::DraftsList);
        select_drafts_tab(state, DraftsTab::Drafts);
        return Some(Vec::new());
    }
    if regions.drafts_tab_scheduled.contains(pos) {
        set_focus(state, FocusPane::DraftsList);
        select_drafts_tab(state, DraftsTab::Scheduled);
        return Some(Vec::new());
    }
    if regions.drafts_list.contains(pos) {
        set_focus(state, FocusPane::DraftsList);
        let idx = regions.drafts_list_offset
            + usize::from(pos.y.saturating_sub(regions.drafts_list.y)) / 2;
        if idx < state.active_drafts_tab_len() {
            state.drafts_view.selected_index = idx;
            return Some(confirm_selected_drafts_view_item(state));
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
                let change = state.toggle_sidebar_section(&header.id);
                return super::mute::category_collapse_effects(state, change);
            }
            Some(SidebarRow::Channel(entry)) => {
                set_focus(state, FocusPane::Composer);
                return open_channel_by_id(state, entry.channel.id);
            }
            Some(SidebarRow::ThreadsView) => {
                state.selected_row = row_idx;
                return open_threads_view(state, None);
            }
            Some(SidebarRow::DraftsView) => {
                state.selected_row = row_idx;
                return open_drafts_view(state, None);
            }
            Some(SidebarRow::ShowMore { section_id, .. }) => {
                set_focus(state, FocusPane::Sidebar);
                state.expand_sidebar_section_limit(&section_id);
                return Vec::new();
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
    if regions.drafts_list.contains(pos) {
        let count = state.active_drafts_tab_len();
        state
            .drafts_view
            .move_selection(if scroll_up { -1 } else { 1 }, count);
        return Vec::new();
    }
    if regions.sidebar.contains(pos) && state.sidebar_move.is_none() {
        state.move_sidebar(if scroll_up { -1 } else { 1 });
    }
    Vec::new()
}

fn handle_stream_click(stream: &mut MessageStreamState, pos: Position, rect: Rect, top_line: u16) {
    if let Some(hit) = stream.hit_inline_scrollbar(pos.x, pos.y, rect, top_line) {
        stream.selected_post_id = Some(hit.post_id);
        let rel_col = pos.x.saturating_sub(rect.x);
        apply_inline_scrollbar_click(stream, hit, rel_col);
    } else {
        stream.select_at_screen_row(pos.y, rect.y, top_line);
    }
}

fn apply_inline_scrollbar_click(
    stream: &mut MessageStreamState,
    hit: InlineScrollbarHit,
    rel_col: u16,
) {
    let offset = rel_col.saturating_sub(hit.start_col);
    if offset < 2 {
        stream.scroll_post_horizontal(hit.post_id, -HORIZONTAL_SCROLL_STEP);
        return;
    }
    if offset >= hit.width.saturating_sub(2) {
        stream.scroll_post_horizontal(hit.post_id, HORIZONTAL_SCROLL_STEP);
        return;
    }
    let track_w = hit.width.saturating_sub(4);
    if track_w <= 1 {
        stream.set_post_scroll_x(hit.post_id, 0);
        return;
    }
    let pos_in_track = offset.saturating_sub(2).min(track_w - 1);
    let denom = u32::from(track_w - 1);
    let target = (u32::from(pos_in_track) * u32::from(hit.max_scroll_x) + denom / 2) / denom;
    stream.set_post_scroll_x(
        hit.post_id,
        u16::try_from(target).unwrap_or(hit.max_scroll_x),
    );
}

fn handle_chat_horizontal_scroll(state: &mut AppState, pos: Position, delta: i16) {
    let regions = state.layout.get();
    if regions.messages_stream.contains(pos) {
        let post_id = state
            .stream
            .post_id_at_screen_row(pos.y, regions.messages_stream.y, regions.stream_top_line)
            .or(state.stream.selected_post_id);
        if let Some(post_id) = post_id {
            state.stream.scroll_post_horizontal(post_id, delta);
        }
    } else if regions.thread_stream.contains(pos)
        && let Some(thread) = state.thread.as_deref_mut()
    {
        let post_id = thread
            .stream
            .post_id_at_screen_row(
                pos.y,
                regions.thread_stream.y,
                regions.thread_stream_top_line,
            )
            .or(thread.stream.selected_post_id);
        if let Some(post_id) = post_id {
            thread.stream.scroll_post_horizontal(post_id, delta);
        }
    }
}

fn set_focus(state: &mut AppState, pane: FocusPane) {
    state.focus = pane;
    state.sync_composer_focus();
}
