//! Canonical 5-row Charm app shell, 2-row sidebar brand header, and minimum-size guard.

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};

use crate::{
    Theme, render_horizontal_divider, render_vertical_divider, sanitize_terminal_text,
    truncate_to_width,
};

/// Minimum terminal width supported by `kerm` TUIs before showing a resize notice.
pub const MIN_TERMINAL_WIDTH: u16 = 60;

/// Minimum terminal height supported by `kerm` TUIs before showing a resize notice.
pub const MIN_TERMINAL_HEIGHT: u16 = 16;

/// Computed screen regions produced by [`render_app_shell`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShellLayout {
    /// Left sidebar column (`28` cols, or clamped on narrow terminals).
    pub sidebar: Rect,
    /// Right primary workspace column.
    pub main: Rect,
    /// Priority-aware footer status strip row.
    pub status_strip: Rect,
    /// Bottom Charm keycap help bar row.
    pub help_bar: Rect,
}

/// Renders the canonical 5-row Charm root frame, ambient vertical divider (`│`), and footer rule.
pub fn render_app_shell(frame: &mut Frame<'_>, area: Rect, theme: &Theme) -> ShellLayout {
    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(10),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(area);

    let sidebar_width = if area.width < 70 {
        (area.width / 3).clamp(16, 28)
    } else {
        28
    };
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(sidebar_width),
            Constraint::Length(1),
            Constraint::Min(24),
        ])
        .split(root[0]);

    render_vertical_divider(frame, columns[1], theme);
    render_horizontal_divider(frame, root[1], theme, false);

    ShellLayout {
        sidebar: columns[0],
        main: columns[2],
        status_strip: root[2],
        help_bar: root[4],
    }
}

/// Renders the canonical 2-row sidebar brand pill header (`  [ brand ]  subtitle`) + focus rule.
pub fn render_brand_header(
    frame: &mut Frame<'_>,
    area: Rect,
    header: (&str, &str),
    focused: bool,
    theme: &Theme,
) {
    let (brand, subtitle) = header;
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    let pill = Span::styled(format!(" {brand} "), theme.pill_style());
    let clean_sub = sanitize_terminal_text(subtitle);
    let budget = usize::from(rows[0].width).saturating_sub(2 + pill.width() + 2 + 1);
    let trimmed = truncate_to_width(&clean_sub, budget);

    let line = Line::from(vec![
        Span::raw("  "),
        pill,
        Span::styled(
            format!("  {trimmed}"),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        ),
    ]);
    frame.render_widget(Paragraph::new(line), rows[0]);
    render_horizontal_divider(frame, rows[1], theme, focused);
}

/// Renders the centered 2-line Charm resize notice when the terminal is below `60×16`.
pub fn render_too_small(frame: &mut Frame<'_>, area: Rect, title: &str, hint: &str, theme: &Theme) {
    let lines = vec![
        Line::from(Span::styled(
            title.to_owned(),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            hint.to_owned(),
            Style::default().fg(theme.text_muted),
        )),
    ];
    let top_pad = area.height.saturating_sub(2) / 2;
    let box_area = Rect::new(
        area.x,
        area.y.saturating_add(top_pad),
        area.width,
        area.height.saturating_sub(top_pad),
    );
    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true }),
        box_area,
    );
}
