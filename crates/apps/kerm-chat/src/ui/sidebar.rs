//! Left sidebar: pill brand header, grouped channels/DMs, unread badges.

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
};
use rust_i18n::t;

use super::sidebar_rows::build_row_item;
use crate::state::{AppState, ChannelEntry, FocusPane, LoadStatus, Overlay, SidebarRow};

/// Renders the sidebar into `area`.
pub(crate) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let header_h = kerm_tui::header_height(frame.area().height, &state.theme);
    let top_gap = u16::from(header_h >= 3);
    let chip_text = sidebar_chip_text(state);
    let (header_area, chip_area, list_area) = if chip_text.is_some() {
        let sections = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(header_h),
                Constraint::Length(top_gap),
                Constraint::Length(1),
                Constraint::Min(3),
            ])
            .split(area);
        (sections[0], Some(sections[2]), sections[3])
    } else {
        let sections = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(header_h),
                Constraint::Length(top_gap),
                Constraint::Min(4),
            ])
            .split(area);
        (sections[0], None, sections[2])
    };

    let brand = t!("app.name");
    let workspace = state
        .active_server()
        .map_or("…", |server| server.display_name.as_str());
    let sidebar_focused = state.focus == FocusPane::Sidebar && state.overlay == Overlay::None;
    kerm_tui::render_brand_header(
        frame,
        header_area,
        (&brand, workspace),
        sidebar_focused,
        &state.theme,
    );
    if let (Some(chip), Some(raw)) = (chip_area, chip_text.as_deref()) {
        render_sidebar_chip(frame, chip, raw, state);
    }
    render_channel_list(frame, list_area, state);
}

fn sidebar_chip_text(state: &AppState) -> Option<String> {
    if state.sidebar_move.is_some() {
        Some(format!("  ↕ {}", t!("sidebar.move_mode_active")))
    } else if state.sidebar_unread_only {
        Some(format!("  ● {}", t!("sidebar.unread_filter_active")))
    } else {
        None
    }
}

fn render_sidebar_chip(frame: &mut Frame<'_>, area: Rect, raw: &str, state: &AppState) {
    let text = truncate_to_width(raw, usize::from(area.width));
    let chip = Paragraph::new(Line::from(Span::styled(
        text,
        Style::default()
            .fg(state.theme.accent)
            .add_modifier(Modifier::BOLD),
    )));
    frame.render_widget(chip, area);
}

fn render_channel_list(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    if state.load_status == LoadStatus::LoadingWorkspace {
        let spin = state.spinner_glyph();
        let loading = Paragraph::new(Line::from(vec![
            Span::styled(
                format!("  {spin} "),
                Style::default().fg(state.theme.accent),
            ),
            Span::styled(
                t!("app.loading").into_owned(),
                Style::default().fg(state.theme.text_muted),
            ),
        ]));
        frame.render_widget(loading, area);
        return;
    }

    if state.sidebar_rows.is_empty() {
        let empty = Paragraph::new(Line::from(Span::styled(
            format!("  {}", t!("sidebar.empty")),
            Style::default().fg(state.theme.text_muted),
        )));
        frame.render_widget(empty, area);
        return;
    }

    let focused = state.focus == FocusPane::Sidebar && state.overlay == Overlay::None;
    let items = build_sidebar_items(state, focused, usize::from(area.width));

    let list = if focused && state.sidebar_move.is_none() {
        List::new(items).highlight_style(state.theme.selection_style())
    } else {
        List::new(items)
    };

    let mut list_state = ListState::default();
    list_state.select(Some(sidebar_visual_index(
        &state.sidebar_rows,
        state.selected_row,
    )));
    frame.render_stateful_widget(list, area, &mut list_state);

    let mut regions = state.layout.get();
    regions.sidebar_list = area;
    regions.sidebar_offset = list_state.offset();
    state.layout.set(regions);
}

fn build_sidebar_items(state: &AppState, focused: bool, width: usize) -> Vec<ListItem<'_>> {
    let mut items = Vec::with_capacity(sidebar_visual_len(&state.sidebar_rows));
    for (idx, row) in state.sidebar_rows.iter().enumerate() {
        if sidebar_has_spacer_before(&state.sidebar_rows, idx) {
            items.push(ListItem::new(Line::raw("")));
        }
        items.push(build_row_item(
            row,
            idx == state.selected_row,
            focused,
            width,
            state,
        ));
    }
    items
}

/// Canonical unread/mention badge kind shared between the sidebar and Quick Switcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UnreadBadge {
    Mention(u64),
    Unread(u64),
}

/// Computes the canonical unread or mention badge for a channel (supporting Collapsed Reply Threads).
pub(super) fn resolve_unread_badge(entry: &ChannelEntry) -> Option<UnreadBadge> {
    let mentions = crate::state::effective_mention_count(&entry.unread);
    if mentions > 0 {
        return Some(UnreadBadge::Mention(mentions));
    }
    if entry.muted {
        return None;
    }
    let unreads = entry.unread.unread_root_count;
    if unreads > 0 {
        return Some(UnreadBadge::Unread(unreads));
    }
    None
}

pub(super) use kerm_tui::truncate_to_width;

/// Returns `true` when a blank visual spacer line is rendered immediately above `rows[idx]`.
fn sidebar_has_spacer_before(rows: &[SidebarRow], idx: usize) -> bool {
    idx > 0 && matches!(rows.get(idx), Some(SidebarRow::Header(_)))
}

/// Returns total rendered visual row count including blank section spacers.
pub(crate) fn sidebar_visual_len(rows: &[SidebarRow]) -> usize {
    let spacers = (1..rows.len())
        .filter(|&idx| sidebar_has_spacer_before(rows, idx))
        .count();
    rows.len() + spacers
}

/// Maps a logical `sidebar_rows` index to its visual index in the rendered sidebar list.
pub(crate) fn sidebar_visual_index(rows: &[SidebarRow], logical_idx: usize) -> usize {
    if rows.is_empty() {
        return 0;
    }
    let last = logical_idx.min(rows.len() - 1);
    let spacers_before = (1..=last)
        .filter(|&idx| sidebar_has_spacer_before(rows, idx))
        .count();
    logical_idx + spacers_before
}

/// Maps a rendered visual row index back to a logical `sidebar_rows` index (`None` on spacers).
pub(crate) fn sidebar_logical_index(rows: &[SidebarRow], visual_idx: usize) -> Option<usize> {
    let mut cursor = 0_usize;
    for logical_idx in 0..rows.len() {
        if sidebar_has_spacer_before(rows, logical_idx) {
            if cursor == visual_idx {
                return None;
            }
            cursor += 1;
        }
        if cursor == visual_idx {
            return Some(logical_idx);
        }
        cursor += 1;
    }
    None
}
