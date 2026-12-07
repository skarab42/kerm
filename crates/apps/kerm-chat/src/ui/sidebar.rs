//! Frameless Charm-style left sidebar: pill brand header, grouped channels/DMs, unread badges.

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
};
use rust_i18n::t;

use super::sidebar_rows::build_row_item;
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ChannelEntry, FocusPane, LoadStatus},
};

/// Renders the frameless Charm sidebar into `area`.
pub(crate) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(4)])
        .split(area);

    render_brand_header(frame, sections[0], state);
    render_channel_list(frame, sections[1], state);
}

fn render_brand_header(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    let raw_workspace = state.active_server().map_or_else(
        || "…".to_owned(),
        |server| sanitize_terminal_text(&server.display_name),
    );
    let pill = Span::styled(format!(" {} ", t!("app.name")), state.theme.pill_style());
    let budget = usize::from(rows[0].width).saturating_sub(2 + pill.width() + 2 + 1);
    let workspace = truncate_to_width(&raw_workspace, budget);

    let line = Line::from(vec![
        Span::raw("  "),
        pill,
        Span::styled(
            format!("  {workspace}"),
            Style::default()
                .fg(state.theme.text)
                .add_modifier(Modifier::BOLD),
        ),
    ]);
    frame.render_widget(Paragraph::new(line), rows[0]);

    let focused = state.focus == FocusPane::Sidebar;
    super::render_horizontal_divider(frame, rows[1], &state.theme, focused);
}

fn render_channel_list(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    if state.load_status == LoadStatus::LoadingWorkspace {
        let spin = crate::ui::spinner_glyph(state.spinner_frame);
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

    let focused = state.focus == FocusPane::Sidebar;
    let width = usize::from(area.width);
    let items: Vec<ListItem<'_>> = state
        .sidebar_rows
        .iter()
        .enumerate()
        .map(|(idx, row)| build_row_item(row, idx == state.selected_row, focused, width, state))
        .collect();

    let list = if focused {
        List::new(items).highlight_style(state.theme.selection_style())
    } else {
        List::new(items)
    };

    let mut list_state = ListState::default();
    list_state.select(Some(state.selected_row));
    frame.render_stateful_widget(list, area, &mut list_state);

    let mut regions = state.layout.get();
    regions.sidebar_list = area;
    regions.sidebar_offset = list_state.offset();
    state.layout.set(regions);
}

/// Canonical unread/mention badge kind shared between the sidebar and Quick Switcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UnreadBadge {
    Mention(u64),
    Unread(u64),
}

/// Computes the canonical unread or mention badge for a channel (supporting Collapsed Reply Threads).
pub(super) fn resolve_unread_badge(entry: &ChannelEntry) -> Option<UnreadBadge> {
    let mentions = entry
        .unread
        .mention_root_count
        .max(entry.unread.mention_count)
        .max(entry.unread.urgent_mention_count);
    if mentions > 0 {
        return Some(UnreadBadge::Mention(mentions));
    }
    let unreads = entry
        .unread
        .unread_root_count
        .max(entry.unread.unread_count);
    if unreads > 0 {
        return Some(UnreadBadge::Unread(unreads));
    }
    None
}

/// Truncates `text` to at most `max_width` terminal display cells, appending `…` if truncated.
pub(super) fn truncate_to_width(text: &str, max_width: usize) -> String {
    if Span::raw(text).width() <= max_width {
        return text.to_owned();
    }
    if max_width == 0 {
        return String::new();
    }
    if max_width == 1 {
        return "…".to_owned();
    }
    let limit = max_width - 1;
    let mut out = String::new();
    let mut used = 0;
    let mut buf = [0_u8; 4];
    for ch in text.chars() {
        let s: &str = ch.encode_utf8(&mut buf);
        let w = Span::raw(s).width();
        if used + w > limit {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push('…');
    out
}
