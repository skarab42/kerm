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
    render_horizontal_divider_with_right_label(frame, area, theme, focused, None);
}

/// Renders a single-row horizontal rule (`━` in `theme.accent` when focused, `─` otherwise),
/// optionally embedding a right-aligned styled label with a 1-cell trailing rule cap.
pub fn render_horizontal_divider_with_right_label(
    frame: &mut Frame<'_>,
    area: Rect,
    theme: &Theme,
    focused: bool,
    right_label: Option<(&str, Style)>,
) {
    if area.is_empty() {
        return;
    }
    let (ch, color) = if focused {
        ('━', theme.accent)
    } else {
        ('─', theme.divider)
    };
    let rule_style = Style::default().fg(color);
    let width = usize::from(area.width);
    let Some((label, label_style)) = right_label.filter(|(text, _)| !text.is_empty()) else {
        let line: String = std::iter::repeat_n(ch, width).collect();
        frame.render_widget(Paragraph::new(line).style(rule_style), area);
        return;
    };

    let label_span = Span::styled(label, label_style);
    let label_w = label_span.width();
    if label_w >= width {
        let truncated = crate::truncate_to_width(label, width);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(truncated, label_style))),
            area,
        );
        return;
    }

    let trailing = usize::from(width.saturating_sub(label_w) >= 2);
    let leading = width.saturating_sub(label_w + trailing);
    let mut spans = Vec::with_capacity(3);
    if leading > 0 {
        spans.push(Span::styled(
            std::iter::repeat_n(ch, leading).collect::<String>(),
            rule_style,
        ));
    }
    spans.push(label_span);
    if trailing > 0 {
        spans.push(Span::styled(ch.to_string(), rule_style));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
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

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend, layout::Rect, style::Style};

    use super::render_horizontal_divider_with_right_label;
    use crate::{Theme, ThemePreset};

    fn render_row(
        width: u16,
        focused: bool,
        label: Option<(&str, Style)>,
    ) -> Result<String, std::convert::Infallible> {
        let backend = TestBackend::new(width, 1);
        let mut terminal = Terminal::new(backend)?;
        let theme = Theme::from_preset(ThemePreset::Charm);
        terminal.draw(|frame| {
            render_horizontal_divider_with_right_label(
                frame,
                Rect::new(0, 0, width, 1),
                &theme,
                focused,
                label,
            );
        })?;
        let buf = terminal.backend().buffer();
        Ok((0..width).map(|x| buf[(x, 0)].symbol()).collect::<String>())
    }

    #[test]
    fn horizontal_divider_with_right_label_renders_cleanly_at_normal_and_narrow_widths()
    -> Result<(), std::convert::Infallible> {
        let style = Style::default();
        assert_eq!(render_row(6, true, None)?, "━━━━━━");
        assert_eq!(render_row(6, false, None)?, "──────");
        assert_eq!(
            render_row(16, true, Some((" 10/12 ", style)))?,
            "━━━━━━━━ 10/12 ━"
        );
        assert_eq!(render_row(8, false, Some((" 10/12 ", style)))?, "─ 10/12 ");
        let narrow = render_row(5, true, Some((" 10/12 ", style)))?;
        assert_eq!(narrow.chars().count(), 5);
        Ok(())
    }
}
