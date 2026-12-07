//! Centered Charm-styled modal overlays (`/help` and `Ctrl+K` Quick Switcher).

use kerm_chat_api::models::channel::ChannelType;
use kerm_tui::{Theme, ThemePreset};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Padding, Paragraph, Wrap},
};
use rust_i18n::t;

use super::sidebar::{UnreadBadge, resolve_unread_badge, truncate_to_width};
use crate::{
    command::COMMAND_SPECS,
    format::sanitize_terminal_text,
    state::{AppState, ChannelEntry, Overlay, QuickSwitcherState},
    ui::render_modal_footer,
};

/// Renders the active modal overlay (if any) centered over `area`.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    match &state.overlay {
        Overlay::None => {}
        Overlay::Help => render_help_modal(frame, area, state),
        Overlay::QuickSwitcher(sw) => render_quick_switcher(frame, area, state, sw),
        Overlay::ThemePicker(picker) => super::theme_picker::render(frame, area, state, *picker),
        Overlay::StatusPicker(picker) => super::status_picker::render(frame, area, state, *picker),
        Overlay::WorkspacePicker(picker) => {
            super::workspace_picker::render(frame, area, state, *picker);
        }
        Overlay::DeleteConfirm(confirm) => {
            super::delete_confirm::render(frame, area, state, confirm);
        }
        Overlay::ReactionPicker(picker) => {
            super::reaction_picker::render(frame, area, state, picker);
        }
        Overlay::MediaPreview(preview) => {
            super::media_preview::render(frame, area, state, preview);
        }
    }
}

fn render_help_modal(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let theme = &state.theme;
    let modal = centered_rect(area, 76, 22);
    let mut regions = state.layout.get();
    regions.overlay_modal = modal;
    state.layout.set(regions);
    frame.render_widget(Clear, modal);

    let title = format!(" {} ", t!("help_modal.title"));
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme.border_style(true))
        .padding(Padding::new(2, 2, 0, 0))
        .title(Span::styled(title, theme.title_style(true)));
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(4), Constraint::Length(1)])
        .split(inner);

    let lines = build_help_lines(theme);
    let body = Paragraph::new(lines).wrap(Wrap { trim: false });
    let total_rows = u16::try_from(body.line_count(chunks[0].width)).unwrap_or(u16::MAX);
    let max_scroll = total_rows.saturating_sub(chunks[0].height);
    let mut regions = state.layout.get();
    regions.help_max_scroll = max_scroll;
    state.layout.set(regions);

    let scroll = state.help_scroll.min(max_scroll);
    frame.render_widget(body.scroll((scroll, 0)), chunks[0]);

    let close = t!("help_modal.close");
    let scroll_lbl = t!("help.scroll");
    if max_scroll > 0 {
        render_modal_footer(
            frame,
            chunks[1],
            &[("↑/↓", &scroll_lbl), ("Esc", &close), ("↵", &close)],
            state,
        );
    } else {
        render_modal_footer(frame, chunks[1], &[("Esc", &close), ("↵", &close)], state);
    }
}

fn build_help_lines(theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = help_keybinding_lines(theme);
    lines.push(Line::raw(""));
    lines.extend(help_command_lines(theme));
    lines
}

fn help_keybinding_lines(theme: &Theme) -> Vec<Line<'static>> {
    let title = t!("help_modal.keys_section");
    let rows = [
        ("Ctrl+K", t!("help_modal.key_switcher")),
        ("Tab · h/l", t!("help_modal.key_focus")),
        ("Alt+↑ / Alt+↓", t!("help_modal.key_channels")),
        ("Shift+↵ / Ctrl+J", t!("help_modal.key_newline")),
        ("↵/t · e/d/r", t!("help_modal.key_messages")),
        ("Esc / Ctrl+C", t!("help_modal.key_esc")),
    ];
    let mut lines = vec![section_heading(&title, theme)];
    lines.extend(rows.iter().map(|(lhs, rhs)| help_row(lhs, rhs, theme)));
    lines
}

fn help_command_lines(theme: &Theme) -> Vec<Line<'static>> {
    let title = t!("help_modal.commands_section");
    let available = ThemePreset::available_names();
    let mut lines = vec![section_heading(&title, theme)];
    lines.extend(COMMAND_SPECS.iter().map(|spec| {
        let desc = if spec.name == "theme" {
            t!(spec.help_key, available = available.as_str())
        } else {
            t!(spec.help_key)
        };
        help_row(spec.usage, &desc, theme)
    }));
    lines
}

fn section_heading(title: &str, theme: &Theme) -> Line<'static> {
    Line::from(Span::styled(
        title.to_owned(),
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    ))
}

fn help_row(lhs: &str, rhs: &str, theme: &Theme) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            format!("{lhs:<19}"),
            Style::default()
                .fg(theme.accent_secondary)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(rhs.to_owned(), Style::default().fg(theme.text)),
    ])
}

fn render_quick_switcher(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    sw: &QuickSwitcherState,
) {
    let modal = centered_rect(area, 58, 16);
    let mut regions = state.layout.get();
    regions.overlay_modal = modal;
    state.layout.set(regions);
    frame.render_widget(Clear, modal);

    let title = format!(" {} ", t!("switcher.title"));
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(state.theme.border_style(true))
        .padding(Padding::new(1, 1, 0, 0))
        .title(Span::styled(title, state.theme.title_style(true)));
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // filter input
            Constraint::Length(1), // divider
            Constraint::Min(3),    // results list
            Constraint::Length(1), // footer hint
        ])
        .split(inner);

    render_switcher_input(frame, chunks[0], &sw.query, &state.theme);
    let rule = "─".repeat(usize::from(chunks[1].width));
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            rule,
            Style::default().fg(state.theme.divider),
        ))),
        chunks[1],
    );
    render_switcher_results(frame, chunks[2], state, sw);

    let nav = t!("help.nav");
    let open = t!("help.open");
    let cancel = t!("switcher.cancel");
    render_modal_footer(
        frame,
        chunks[3],
        &[("↑/↓", &nav), ("↵", &open), ("Esc", &cancel)],
        state,
    );
}

fn render_switcher_input(frame: &mut Frame<'_>, area: Rect, query: &str, theme: &Theme) {
    let line = if query.is_empty() {
        Line::from(vec![
            Span::styled(
                "❯ ",
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                t!("switcher.placeholder").into_owned(),
                Style::default().fg(theme.text_muted),
            ),
        ])
    } else {
        let safe = sanitize_terminal_text(query);
        Line::from(vec![
            Span::styled(
                "❯ ",
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(safe, Style::default().fg(theme.text)),
            Span::styled("█", Style::default().fg(theme.accent)),
        ])
    };
    frame.render_widget(Paragraph::new(line), area);
}

fn render_switcher_results(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    sw: &QuickSwitcherState,
) {
    let entries = state.filtered_switcher_entries(&sw.query);
    if entries.is_empty() {
        let empty = Line::from(Span::styled(
            format!("  {}", t!("switcher.empty")),
            Style::default().fg(state.theme.text_muted),
        ));
        frame.render_widget(Paragraph::new(empty), area);
        return;
    }

    let visible = usize::from(area.height).max(1);
    let selected = sw.selected.min(entries.len().saturating_sub(1));
    let start = if selected >= visible {
        selected + 1 - visible
    } else {
        0
    };
    let mut regions = state.layout.get();
    regions.switcher_list = area;
    regions.switcher_offset = start;
    state.layout.set(regions);
    let end = (start + visible).min(entries.len());

    let width = usize::from(area.width);
    let lines: Vec<Line<'static>> = entries[start..end]
        .iter()
        .enumerate()
        .map(|(offset, entry)| {
            let is_selected = start + offset == selected;
            switcher_row_line(entry, is_selected, width, &state.theme)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn switcher_row_line(
    entry: &ChannelEntry,
    selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let prefix = match entry.channel.kind {
        ChannelType::Public => "# ",
        ChannelType::Private => "🔒 ",
        ChannelType::Direct | ChannelType::Group => "@ ",
    };
    let badge_span = resolve_unread_badge(entry).map(|badge| build_switcher_badge(badge, theme));
    let base_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else if entry.unread.has_unread || badge_span.is_some() {
        Style::default().fg(theme.text).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let marker = if selected { "▸ " } else { "  " };
    let reserved = Span::raw(marker).width()
        + Span::raw(prefix).width()
        + badge_span.as_ref().map_or(0, |s| 1 + s.width());
    let label = truncate_to_width(
        &sanitize_terminal_text(&entry.label),
        width.saturating_sub(reserved),
    );

    let mut spans = vec![Span::styled(format!("{marker}{prefix}{label}"), base_style)];
    if let Some(span) = badge_span {
        spans.push(Span::raw(" "));
        spans.push(span);
    }
    Line::from(spans)
}

fn build_switcher_badge(badge: UnreadBadge, theme: &Theme) -> Span<'static> {
    let (label, bg) = match badge {
        UnreadBadge::Mention(count) => (format!(" @{count} "), theme.badge_mention),
        UnreadBadge::Unread(count) => (format!(" {count} "), theme.badge_unread),
    };
    let style = if theme.monochrome {
        Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD)
    } else {
        Style::default()
            .bg(bg)
            .fg(theme.badge_fg)
            .add_modifier(Modifier::BOLD)
    };
    Span::styled(label, style)
}

pub(super) fn centered_rect(area: Rect, max_width: u16, max_height: u16) -> Rect {
    let width = max_width.min(area.width.saturating_sub(4)).max(20);
    let height = max_height.min(area.height.saturating_sub(2)).max(8);
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    Rect::new(x, y, width.min(area.width), height.min(area.height))
}
