//! Frameless Charm-style left sidebar: pill brand header, grouped channels/DMs, unread badges.

use kchat_api::models::{channel::ChannelType, user::PresenceState};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
};
use rust_i18n::t;

use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ChannelEntry, FocusPane, LoadStatus, SidebarRow},
    theme::Theme,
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
    let workspace = state.active_server().map_or_else(
        || "…".to_owned(),
        |server| sanitize_terminal_text(&server.display_name),
    );

    let line = Line::from(vec![
        Span::raw("  "),
        Span::styled(format!(" {} ", t!("app.name")), state.theme.pill_style()),
        Span::styled(
            format!("  {workspace}"),
            Style::default()
                .fg(state.theme.text)
                .add_modifier(Modifier::BOLD),
        ),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

fn render_channel_list(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    if state.load_status == LoadStatus::LoadingWorkspace {
        let loading = Paragraph::new(Line::from(Span::styled(
            format!("  {}", t!("app.loading")),
            Style::default().fg(state.theme.text_muted),
        )));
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
    let items: Vec<ListItem<'_>> = state
        .sidebar_rows
        .iter()
        .enumerate()
        .map(|(idx, row)| build_row_item(row, idx == state.selected_row, focused, state))
        .collect();

    let list = if focused {
        List::new(items).highlight_style(
            Style::default()
                .bg(state.theme.selection_bg)
                .fg(state.theme.selection_fg),
        )
    } else {
        List::new(items)
    };

    let mut list_state = ListState::default();
    list_state.select(Some(state.selected_row));
    frame.render_stateful_widget(list, area, &mut list_state);
}

fn build_row_item<'a>(
    row: &'a SidebarRow,
    is_selected: bool,
    sidebar_focused: bool,
    state: &AppState,
) -> ListItem<'a> {
    match row {
        SidebarRow::Header(title) => ListItem::new(Line::from(Span::styled(
            format!("  {title}"),
            Style::default()
                .fg(state.theme.text_muted)
                .add_modifier(Modifier::BOLD),
        ))),
        SidebarRow::Channel(entry) => {
            build_channel_item(entry, is_selected, sidebar_focused, state)
        }
    }
}

fn build_channel_item<'a>(
    entry: &'a ChannelEntry,
    is_selected: bool,
    sidebar_focused: bool,
    state: &AppState,
) -> ListItem<'a> {
    let is_active = state.active_channel_id == Some(entry.channel.id);
    let (prefix, prefix_color) = channel_prefix(entry, &state.theme);

    let bar = if is_active || (is_selected && sidebar_focused) {
        Span::styled("▎ ", Style::default().fg(state.theme.accent))
    } else {
        Span::raw("  ")
    };

    let mut name_style = Style::default().fg(state.theme.text);
    if entry.unread.has_unread || is_active {
        name_style = name_style.add_modifier(Modifier::BOLD);
    }
    if is_active {
        name_style = name_style.fg(state.theme.accent);
    }

    let mut spans = vec![
        bar,
        Span::styled(format!("{prefix} "), Style::default().fg(prefix_color)),
        Span::styled(sanitize_terminal_text(&entry.label), name_style),
    ];

    append_unread_badge(&mut spans, entry, &state.theme);
    ListItem::new(Line::from(spans))
}

fn append_unread_badge(spans: &mut Vec<Span<'_>>, entry: &ChannelEntry, theme: &Theme) {
    if entry.unread.mention_root_count > 0 || entry.unread.mention_count > 0 {
        let count = entry
            .unread
            .mention_root_count
            .max(entry.unread.mention_count);
        spans.push(Span::styled(
            format!("  @{count}"),
            Style::default()
                .fg(theme.badge_mention)
                .add_modifier(Modifier::BOLD),
        ));
    } else if entry.unread.unread_root_count > 0 || entry.unread.unread_count > 0 {
        let count = entry
            .unread
            .unread_root_count
            .max(entry.unread.unread_count);
        spans.push(Span::styled(
            format!("  {count}"),
            Style::default()
                .fg(theme.badge_unread)
                .add_modifier(Modifier::BOLD),
        ));
    }
}

const fn channel_prefix(entry: &ChannelEntry, theme: &Theme) -> (&'static str, Color) {
    match entry.channel.kind {
        ChannelType::Public => ("#", theme.text_muted),
        ChannelType::Private => ("·", theme.accent_secondary),
        ChannelType::Group => ("@", theme.accent_secondary),
        ChannelType::Direct => match entry.peer_status {
            Some(PresenceState::Online) => ("●", theme.status_online),
            Some(PresenceState::Away) => ("◐", theme.status_away),
            Some(PresenceState::Dnd) => ("●", theme.status_dnd),
            Some(PresenceState::Offline | PresenceState::Other(_)) | None => {
                ("○", theme.status_offline)
            }
        },
    }
}
