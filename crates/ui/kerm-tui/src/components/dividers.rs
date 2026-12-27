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

/// Single-cell static fallback glyph rendered by spinners in reduced-motion mode.
pub const STATIC_SPINNER_GLYPH: &str = "⋯";

/// Spinner animation state passed to [`spinner_glyph`] and spinner-rendering components.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpinnerFrame {
    /// Animated Braille spinner indexed by the current tick counter.
    Animated(usize),
    /// Static single-cell fallback glyph for reduced-motion mode ([`STATIC_SPINNER_GLYPH`]).
    Static,
}

impl SpinnerFrame {
    /// Builds a [`SpinnerFrame`] from a tick counter and reduced-motion flag.
    #[must_use]
    pub const fn from_state(frame: usize, reduced_motion: bool) -> Self {
        if reduced_motion {
            Self::Static
        } else {
            Self::Animated(frame)
        }
    }

    /// Returns the single-cell spinner glyph for this state.
    #[must_use]
    pub const fn glyph(self) -> &'static str {
        match self {
            Self::Animated(frame) => SPINNER_FRAMES[frame % SPINNER_FRAMES.len()],
            Self::Static => STATIC_SPINNER_GLYPH,
        }
    }
}

/// Returns the spinner glyph for `frame` (Braille frame when animated, [`STATIC_SPINNER_GLYPH`] when static).
#[must_use]
pub const fn spinner_glyph(frame: SpinnerFrame) -> &'static str {
    frame.glyph()
}

/// Renders a single-row horizontal rule (`━` in `theme.accent` when focused, `─` otherwise).
pub fn render_horizontal_divider(frame: &mut Frame<'_>, area: Rect, theme: &Theme, focused: bool) {
    render_horizontal_divider_with_right_label(frame, area, theme, focused, None);
}

/// Renders an internal modal divider: thin `─` in transparent or `NO_COLOR` modes, and clean
/// `surface_elevated` breathing space when the theme provides an elevated modal surface.
pub fn render_modal_divider(frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    if !theme.has_elevated_surface() {
        render_horizontal_divider(frame, area, theme, false);
    }
}

/// Renders an input-row divider: thin `─` in transparent or `NO_COLOR` modes, and clean
/// breathing space when the theme provides a `surface_input` fill.
pub fn render_input_divider(frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    if !theme.has_input_surface() {
        render_horizontal_divider(frame, area, theme, false);
    }
}

/// Renders a header focus rule: heavy `━` in `theme.accent` when focused, thin `─` when unfocused
/// only in transparent or `NO_COLOR` modes (clean breathing space on panel surfaces).
pub fn render_header_rule(frame: &mut Frame<'_>, area: Rect, theme: &Theme, focused: bool) {
    if focused || !theme.has_panel_surface() {
        render_horizontal_divider(frame, area, theme, focused);
    }
}

/// Renders a composer top divider rule: omitted on `surface_input` themes (still rendering any
/// right-aligned badge cleanly without a rule), and rendered as `━`/`─` in transparent or
/// `NO_COLOR` modes.
pub fn render_composer_rule(
    frame: &mut Frame<'_>,
    area: Rect,
    theme: &Theme,
    focused: bool,
    right_label: Option<(&str, Style)>,
) {
    if area.is_empty() {
        return;
    }
    if !theme.has_input_surface() {
        render_horizontal_divider_with_right_label(frame, area, theme, focused, right_label);
        return;
    }
    if let Some((label, label_style)) = right_label.filter(|(text, _)| !text.is_empty()) {
        let trimmed = crate::truncate_to_width(label, usize::from(area.width));
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(trimmed, label_style)))
                .alignment(Alignment::Right),
            area,
        );
    }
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

/// Renders a vertically and horizontally centered single-row spinner with a muted label.
pub fn render_centered_spinner(
    frame: &mut Frame<'_>,
    area: Rect,
    spinner: SpinnerFrame,
    label: &str,
    theme: &Theme,
) {
    if area.is_empty() {
        return;
    }
    let glyph = spinner_glyph(spinner);
    let line = Line::from(vec![
        Span::styled(format!("{glyph} "), Style::default().fg(theme.accent)),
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

    use super::{
        STATIC_SPINNER_GLYPH, SpinnerFrame, render_centered_spinner, render_composer_rule,
        render_header_rule, render_horizontal_divider_with_right_label, render_input_divider,
        render_modal_divider, spinner_glyph,
    };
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

    #[test]
    fn spinner_frame_from_state_and_centered_spinner_respect_reduced_motion()
    -> Result<(), std::convert::Infallible> {
        assert_eq!(
            SpinnerFrame::from_state(3, false),
            SpinnerFrame::Animated(3)
        );
        assert_eq!(SpinnerFrame::from_state(3, true), SpinnerFrame::Static);
        assert_eq!(spinner_glyph(SpinnerFrame::Animated(0)), "⠋");
        assert_eq!(spinner_glyph(SpinnerFrame::Animated(3)), "⠸");
        assert_eq!(spinner_glyph(SpinnerFrame::Static), STATIC_SPINNER_GLYPH);

        let theme = Theme::from_preset(ThemePreset::Charm);
        let render = |spinner: SpinnerFrame| -> Result<String, std::convert::Infallible> {
            let backend = TestBackend::new(30, 3);
            let mut terminal = Terminal::new(backend)?;
            terminal.draw(|frame| {
                render_centered_spinner(frame, Rect::new(0, 0, 30, 3), spinner, "Loading", &theme);
            })?;
            let buf = terminal.backend().buffer();
            Ok((0..30).map(|x| buf[(x, 1)].symbol()).collect::<String>())
        };

        let animated = render(SpinnerFrame::Animated(2))?;
        assert!(animated.contains("⠹ Loading"));
        let static_row = render(SpinnerFrame::Static)?;
        assert!(static_row.contains(&format!("{STATIC_SPINNER_GLYPH} Loading")));
        Ok(())
    }

    fn render_divider_row(
        theme: &Theme,
        draw_fn: impl FnOnce(&mut ratatui::Frame<'_>, Rect, &Theme),
    ) -> Result<String, std::convert::Infallible> {
        let mut terminal = Terminal::new(TestBackend::new(20, 1))?;
        terminal.draw(|frame| draw_fn(frame, Rect::new(0, 0, 20, 1), theme))?;
        let buf = terminal.backend().buffer();
        Ok((0..20).map(|x| buf[(x, 0)].symbol()).collect::<String>())
    }

    #[test]
    fn header_and_composer_rules_suppress_redundant_lines_on_surface_themes()
    -> Result<(), std::convert::Infallible> {
        let surface = Theme::from_preset(ThemePreset::Charm);
        let mono = Theme::monochrome();
        let mut transparent = Theme::from_preset(ThemePreset::Charm);
        transparent.surface_panel = None;
        transparent.surface_input = None;
        transparent.surface_elevated = None;

        // Header rule: focused always draws `━`; unfocused is blank on surface, `─` on mono/transparent.
        assert_eq!(
            render_divider_row(&surface, |f, a, t| render_header_rule(f, a, t, true))?,
            "━".repeat(20)
        );
        assert_eq!(
            render_divider_row(&surface, |f, a, t| render_header_rule(f, a, t, false))?,
            " ".repeat(20)
        );
        for fallback in [&mono, &transparent] {
            assert_eq!(
                render_divider_row(fallback, |f, a, t| render_header_rule(f, a, t, false))?,
                "─".repeat(20)
            );
        }

        // Composer rule: blank on surface_input (with optional right badge), `━`/`─` on fallback.
        assert_eq!(
            render_divider_row(&surface, |f, a, t| render_composer_rule(
                f, a, t, true, None
            ))?,
            " ".repeat(20)
        );
        let badge_row = render_divider_row(&surface, |f, a, t| {
            render_composer_rule(f, a, t, true, Some((" 10/12 ", Style::default())));
        })?;
        assert!(badge_row.ends_with(" 10/12 "));
        assert!(!badge_row.contains('━') && !badge_row.contains('─'));
        for fallback in [&mono, &transparent] {
            assert_eq!(
                render_divider_row(fallback, |f, a, t| render_composer_rule(
                    f, a, t, true, None
                ))?,
                "━".repeat(20)
            );
        }
        Ok(())
    }

    #[test]
    fn modal_divider_suppresses_line_on_elevated_surface() -> Result<(), std::convert::Infallible> {
        let surface = Theme::from_preset(ThemePreset::Charm);
        let mono = Theme::monochrome();
        let mut transparent = Theme::from_preset(ThemePreset::Charm);
        transparent.surface_elevated = None;

        assert_eq!(
            render_divider_row(&surface, render_modal_divider)?,
            " ".repeat(20)
        );
        for fallback in [&mono, &transparent] {
            assert_eq!(
                render_divider_row(fallback, render_modal_divider)?,
                "─".repeat(20)
            );
        }
        Ok(())
    }

    #[test]
    fn input_divider_suppresses_line_on_input_surface() -> Result<(), std::convert::Infallible> {
        let surface = Theme::from_preset(ThemePreset::Charm);
        let mono = Theme::monochrome();
        let mut transparent = Theme::from_preset(ThemePreset::Charm);
        transparent.surface_input = None;

        assert_eq!(
            render_divider_row(&surface, render_input_divider)?,
            " ".repeat(20)
        );
        for fallback in [&mono, &transparent] {
            assert_eq!(
                render_divider_row(fallback, render_input_divider)?,
                "─".repeat(20)
            );
        }
        Ok(())
    }
}
