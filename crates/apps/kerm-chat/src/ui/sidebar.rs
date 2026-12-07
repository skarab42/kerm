//! Frameless Charm-style left sidebar: pill brand header, grouped channels/DMs, unread badges.

use kerm_chat_api::models::{channel::ChannelType, thread::ThreadSummary};
use kerm_tui::Theme;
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
    state::{AppState, ChannelEntry, FocusPane, LoadStatus, SidebarHeader, SidebarRow},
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

fn build_row_item<'a>(
    row: &'a SidebarRow,
    is_selected: bool,
    sidebar_focused: bool,
    width: usize,
    state: &AppState,
) -> ListItem<'a> {
    match row {
        SidebarRow::Spacer => ListItem::new(Line::raw("")),
        SidebarRow::Header(header) => {
            build_header_item(header, is_selected, sidebar_focused, width, state)
        }
        SidebarRow::Thread(summary) => {
            build_thread_item(summary, is_selected, sidebar_focused, width, state)
        }
        SidebarRow::Channel(entry) => {
            build_channel_item(entry, is_selected, sidebar_focused, width, state)
        }
    }
}

fn build_header_item<'a>(
    header: &'a SidebarHeader,
    is_selected: bool,
    sidebar_focused: bool,
    width: usize,
    state: &AppState,
) -> ListItem<'a> {
    let bar = if is_selected && sidebar_focused {
        Span::styled("▎ ", Style::default().fg(state.theme.accent))
    } else {
        Span::raw("  ")
    };
    let chevron = if header.collapsed { "▸ " } else { "▾ " };
    let badge_span = collapsed_header_badge(header, &state.theme);

    let raw_label = if header.collapsed {
        format!("{} ({})", header.title, header.item_count)
    } else {
        header.title.clone()
    };
    let left_prefix_w = 2 + Span::raw(chevron).width();
    let badge_w = badge_span.as_ref().map_or(0, Span::width);
    let max_label_w = width.saturating_sub(left_prefix_w + badge_w + usize::from(badge_w > 0) + 1);
    let label = truncate_to_width(&raw_label, max_label_w);
    let label_fg = if is_selected && sidebar_focused {
        state.theme.text
    } else {
        state.theme.text_muted
    };

    let mut spans = vec![
        bar,
        Span::styled(chevron, Style::default().fg(state.theme.text_muted)),
        Span::styled(
            label.clone(),
            Style::default().fg(label_fg).add_modifier(Modifier::BOLD),
        ),
    ];
    if let Some(badge) = badge_span {
        let pad = width
            .saturating_sub(left_prefix_w + Span::raw(&label).width() + badge_w + 1)
            .max(1);
        spans.push(Span::raw(" ".repeat(pad)));
        spans.push(badge);
    }
    ListItem::new(Line::from(spans))
}

fn collapsed_header_badge(header: &SidebarHeader, theme: &Theme) -> Option<Span<'static>> {
    if !header.collapsed {
        return None;
    }
    if header.unread_mentions > 0 {
        return Some(Span::styled(
            format!("@{}", header.unread_mentions),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    }
    (header.unread_count > 0).then(|| {
        Span::styled(
            format!("• {}", header.unread_count),
            Style::default()
                .fg(theme.accent_secondary)
                .add_modifier(Modifier::BOLD),
        )
    })
}

fn build_thread_item<'a>(
    summary: &'a ThreadSummary,
    is_selected: bool,
    sidebar_focused: bool,
    width: usize,
    state: &AppState,
) -> ListItem<'a> {
    let is_active = state
        .thread
        .as_deref()
        .is_some_and(|t| t.root_post_id == summary.id);
    let bar = if is_active || (is_selected && sidebar_focused) {
        Span::styled("▎ ", Style::default().fg(state.theme.accent))
    } else {
        Span::raw("  ")
    };

    let badge_span = Span::styled(
        if summary.unread_mentions > 0 {
            format!("@{}", summary.unread_mentions)
        } else {
            summary.unread_replies.max(1).to_string()
        },
        Style::default()
            .fg(state.theme.accent)
            .add_modifier(Modifier::BOLD),
    );
    let left_prefix_w = 2 + Span::raw("↳ ").width();
    let badge_w = badge_span.width();
    let raw_preview = sanitize_terminal_text(&summary.post.message);
    let preview = if raw_preview.trim().is_empty() {
        t!("thread.title").into_owned()
    } else {
        truncate_to_width(
            raw_preview.trim(),
            width.saturating_sub(left_prefix_w + badge_w + 2),
        )
    };
    let pad = width
        .saturating_sub(left_prefix_w + Span::raw(&preview).width() + badge_w + 1)
        .max(1);
    let fg = if is_active {
        state.theme.accent
    } else {
        state.theme.text
    };
    ListItem::new(Line::from(vec![
        bar,
        Span::styled("↳ ", Style::default().fg(state.theme.accent_secondary)),
        Span::styled(
            preview,
            Style::default().fg(fg).add_modifier(Modifier::BOLD),
        ),
        Span::raw(" ".repeat(pad)),
        badge_span,
    ]))
}

fn build_channel_item<'a>(
    entry: &'a ChannelEntry,
    is_selected: bool,
    sidebar_focused: bool,
    width: usize,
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

    let badge_span = resolve_unread_badge(entry).map(|b| build_sidebar_badge(b, &state.theme));
    let prefix_str = format!("{prefix} ");
    let left_prefix_w = 2 + Span::raw(&prefix_str).width();
    let badge_w = badge_span.as_ref().map_or(0, Span::width);
    let trailing_pad = usize::from(badge_w > 0);
    let min_gap = usize::from(badge_w > 0);
    let max_label_w = width.saturating_sub(left_prefix_w + badge_w + min_gap + trailing_pad);
    let label = truncate_to_width(&sanitize_terminal_text(&entry.label), max_label_w);
    let label_w = Span::raw(&label).width();

    let mut spans = vec![
        bar,
        Span::styled(prefix_str, Style::default().fg(prefix_color)),
        Span::styled(label, name_style),
    ];
    if let Some(span) = badge_span {
        let gap = width
            .saturating_sub(left_prefix_w + label_w + badge_w + trailing_pad)
            .max(1);
        spans.push(Span::raw(" ".repeat(gap)));
        spans.push(span);
    }
    ListItem::new(Line::from(spans))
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

fn build_sidebar_badge(badge: UnreadBadge, theme: &Theme) -> Span<'static> {
    match badge {
        UnreadBadge::Mention(count) => Span::styled(
            format!("@{count}"),
            Style::default()
                .fg(theme.badge_mention)
                .add_modifier(Modifier::BOLD),
        ),
        UnreadBadge::Unread(count) => Span::styled(
            format!("{count}"),
            Style::default()
                .fg(theme.badge_unread)
                .add_modifier(Modifier::BOLD),
        ),
    }
}

const fn channel_prefix(entry: &ChannelEntry, theme: &Theme) -> (&'static str, Color) {
    match entry.channel.kind {
        ChannelType::Public => ("#", theme.text_muted),
        ChannelType::Private => ("🔒", theme.accent_secondary),
        ChannelType::Group => ("@", theme.accent_secondary),
        ChannelType::Direct => crate::ui::presence_dot(entry.peer_status.as_ref(), theme),
    }
}
