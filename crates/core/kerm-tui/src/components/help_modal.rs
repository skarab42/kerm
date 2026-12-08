//! Scrollable 2-column Charm `/help` modal shared across all `kerm` TUI applications.

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Padding, Paragraph, Wrap},
};

use crate::{Theme, build_help_bar_line, centered_rect, modal_footer_esc_rect};

/// A single titled section inside [`render_help_modal`] (e.g. `KEYBINDINGS` or `SLASH COMMANDS`).
#[derive(Debug, Clone)]
pub struct HelpSection<'a> {
    /// Uppercase section heading.
    pub heading: &'a str,
    /// Two-column `(lhs_key_or_cmd, rhs_description)` rows.
    pub rows: Vec<(String, String)>,
}

/// Localized footer labels for [`render_help_modal`].
#[derive(Debug, Clone, Copy)]
pub struct HelpModalLabels<'a> {
    /// Modal window title.
    pub title: &'a str,
    /// Scroll hint label (shown only when content overflows vertically).
    pub scroll: &'a str,
    /// Close hint label (`Esc` / `↵`).
    pub close: &'a str,
}

/// Recorded layout geometry returned by [`render_help_modal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HelpModalLayout {
    /// Outer modal bounds.
    pub modal: Rect,
    /// Maximum vertical scroll offset for clamping `↑`/`↓`.
    pub max_scroll: u16,
    /// Hit-rect of the `[Esc]` close cue in the footer.
    pub cancel_btn: Option<Rect>,
}

/// Renders the canonical scrollable 2-column Charm `/help` modal.
pub fn render_help_modal(
    frame: &mut Frame<'_>,
    area: Rect,
    content: (&[HelpSection<'_>], u16),
    labels: &HelpModalLabels<'_>,
    theme: &Theme,
) -> HelpModalLayout {
    let (sections, scroll) = content;
    let outer = centered_rect(area, 76, 22);
    frame.render_widget(Clear, outer);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme.border_style(true))
        .padding(Padding::new(2, 2, 0, 0))
        .title(Span::styled(
            format!(" {} ", labels.title),
            theme.title_style(true),
        ));
    let inner = block.inner(outer);
    frame.render_widget(block, outer);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(4), Constraint::Length(1)])
        .split(inner);

    let lines = build_help_lines(sections, theme);
    let body = Paragraph::new(lines).wrap(Wrap { trim: false });
    let total_rows = u16::try_from(body.line_count(chunks[0].width)).unwrap_or(u16::MAX);
    let max_scroll = total_rows.saturating_sub(chunks[0].height);
    frame.render_widget(body.scroll((scroll.min(max_scroll), 0)), chunks[0]);

    let bindings: Vec<(&str, &str)> = if max_scroll > 0 {
        vec![
            ("↑/↓", labels.scroll),
            ("Esc", labels.close),
            ("↵", labels.close),
        ]
    } else {
        vec![("Esc", labels.close), ("↵", labels.close)]
    };
    let cancel_btn = modal_footer_esc_rect(chunks[1], &bindings);
    frame.render_widget(
        Paragraph::new(build_help_bar_line(&bindings, theme)),
        chunks[1],
    );

    HelpModalLayout {
        modal: outer,
        max_scroll,
        cancel_btn,
    }
}

fn build_help_lines(sections: &[HelpSection<'_>], theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for (idx, section) in sections.iter().enumerate() {
        if idx > 0 {
            lines.push(Line::raw(""));
        }
        lines.push(Line::from(Span::styled(
            section.heading.to_owned(),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )));
        for (lhs, rhs) in &section.rows {
            lines.push(Line::from(vec![
                Span::styled(
                    format!("{lhs:<19}"),
                    Style::default()
                        .fg(theme.accent_secondary)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(rhs.clone(), Style::default().fg(theme.text)),
            ]));
        }
    }
    lines
}
