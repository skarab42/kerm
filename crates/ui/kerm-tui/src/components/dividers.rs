//! Focus-aware horizontal rules, ambient vertical dividers, and Braille loading spinner.

use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::Theme;

const SPINNER_FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// Returns the Braille spinner glyph for `frame`.
#[must_use]
pub const fn spinner_glyph(frame: usize) -> &'static str {
    SPINNER_FRAMES[frame % SPINNER_FRAMES.len()]
}

/// Renders a single-row horizontal rule (`━` in `theme.accent` when focused, `─` otherwise).
pub fn render_horizontal_divider(frame: &mut Frame<'_>, area: Rect, theme: &Theme, focused: bool) {
    let (ch, color) = if focused {
        ('━', theme.accent)
    } else {
        ('─', theme.divider)
    };
    let line: String = std::iter::repeat_n(ch, usize::from(area.width)).collect();
    frame.render_widget(Paragraph::new(line).style(Style::default().fg(color)), area);
}

/// Renders a vertically and horizontally centered single-row Braille spinner with a muted label.
pub fn render_centered_spinner(
    frame: &mut Frame<'_>,
    area: Rect,
    spinner_frame: usize,
    label: &str,
    theme: &Theme,
) {
    if area.is_empty() {
        return;
    }
    let spinner = spinner_glyph(spinner_frame);
    let line = Line::from(vec![
        Span::styled(format!("{spinner} "), Style::default().fg(theme.accent)),
        Span::styled(label.to_owned(), Style::default().fg(theme.text_muted)),
    ]);
    let row = Rect::new(
        area.x,
        area.y.saturating_add(area.height / 2),
        area.width,
        1,
    );
    frame.render_widget(Paragraph::new(line).alignment(Alignment::Center), row);
}

/// Renders an ambient single-column vertical divider (`│` in `theme.divider` — never accented).
pub fn render_vertical_divider(frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    let style = Style::default().fg(theme.divider);
    let lines: Vec<Line<'static>> = (0..area.height)
        .map(|_| Line::from(Span::styled("│", style)))
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}
