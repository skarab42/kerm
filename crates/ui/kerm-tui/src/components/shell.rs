//! Canonical 5-row app shell, 2-row sidebar brand header, and minimum-size guard.

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};

use crate::{
    Theme, fill_surface, render_header_rule, render_horizontal_divider, render_vertical_divider,
    sanitize_terminal_text, truncate_to_width,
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
    /// Bottom keycap help bar row.
    pub help_bar: Rect,
}

/// Renders the canonical 5-row root frame, tonal surface fills, vertical seam/divider,
/// and footer rule.
pub fn render_app_shell(frame: &mut Frame<'_>, area: Rect, theme: &Theme) -> ShellLayout {
    fill_surface(frame, area, theme.surface_base);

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

    fill_surface(frame, columns[0], theme.surface_panel);
    fill_surface(frame, root[2].union(root[4]), theme.surface_panel);

    if !(theme.has_panel_surface() && theme.surface_panel != theme.surface_base) {
        render_vertical_divider(frame, columns[1], theme);
    }
    if !theme.has_panel_surface() {
        render_horizontal_divider(frame, root[1], theme, false);
    }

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
    render_header_rule(frame, rows[1], theme, focused);
}

/// Renders the centered 2-line resize notice when the terminal is below `60×16`.
pub fn render_too_small(frame: &mut Frame<'_>, area: Rect, title: &str, hint: &str, theme: &Theme) {
    fill_surface(frame, area, theme.surface_base);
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

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend, layout::Rect, style::Color};

    use super::{ShellLayout, render_app_shell, render_too_small};
    use crate::{Theme, ThemePreset};

    #[test]
    fn app_shell_paints_surfaces_and_uses_tonal_seam_when_panel_differs()
    -> Result<(), std::convert::Infallible> {
        let theme = Theme::from_preset(ThemePreset::Charm);
        let base_bg = theme
            .surface_base
            .unwrap_or_else(|| unreachable!("Charm has surface_base"));
        let panel_bg = theme
            .surface_panel
            .unwrap_or_else(|| unreachable!("Charm has surface_panel"));
        assert_ne!(base_bg, panel_bg);

        let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
        let mut layout = ShellLayout {
            sidebar: Rect::default(),
            main: Rect::default(),
            status_strip: Rect::default(),
            help_bar: Rect::default(),
        };
        terminal.draw(|f| {
            layout = render_app_shell(f, f.area(), &theme);
        })?;
        let buf = terminal.backend().buffer();
        assert_eq!(buf[(layout.sidebar.x, layout.sidebar.y)].bg, panel_bg);
        assert_eq!(
            buf[(layout.status_strip.x, layout.status_strip.y)].bg,
            panel_bg
        );
        // Unified footer tonal band: status strip, spacer, and help bar all use surface_panel.
        assert_eq!(
            buf[(layout.status_strip.x, layout.status_strip.y + 1)].bg,
            panel_bg
        );
        assert_eq!(buf[(layout.help_bar.x, layout.help_bar.y)].bg, panel_bg);
        // Breathing gap above footer (status_strip.y - 1) has no horizontal rule on surface_base.
        let gap_y = layout.status_strip.y - 1;
        assert_eq!(buf[(0, gap_y)].symbol(), " ");
        assert_eq!(buf[(0, gap_y)].bg, base_bg);
        assert_eq!(buf[(layout.main.x, layout.main.y)].bg, base_bg);
        // Clean tonal seam: no vertical box-drawing divider glyph
        let seam_x = layout.sidebar.right();
        assert_eq!(buf[(seam_x, layout.sidebar.y)].symbol(), " ");
        assert_eq!(buf[(seam_x, layout.sidebar.y)].bg, base_bg);
        Ok(())
    }

    #[test]
    fn app_shell_keeps_vertical_divider_in_transparent_and_no_color_modes()
    -> Result<(), std::convert::Infallible> {
        let mut transparent = Theme::from_preset(ThemePreset::Charm);
        transparent.surface_base = None;
        transparent.surface_panel = None;
        let mut t_term = Terminal::new(TestBackend::new(80, 24))?;
        let mut t_layout = ShellLayout {
            sidebar: Rect::default(),
            main: Rect::default(),
            status_strip: Rect::default(),
            help_bar: Rect::default(),
        };
        t_term.draw(|f| {
            t_layout = render_app_shell(f, f.area(), &transparent);
        })?;
        let t_buf = t_term.backend().buffer();
        assert_eq!(
            t_buf[(t_layout.sidebar.right(), t_layout.sidebar.y)].symbol(),
            "│"
        );
        assert_eq!(t_buf[(0, t_layout.status_strip.y - 1)].symbol(), "─");
        assert_eq!(
            t_buf[(t_layout.sidebar.x, t_layout.sidebar.y)].bg,
            Color::Reset
        );

        let mono = Theme::monochrome();
        let mut m_term = Terminal::new(TestBackend::new(80, 24))?;
        let mut m_layout = ShellLayout {
            sidebar: Rect::default(),
            main: Rect::default(),
            status_strip: Rect::default(),
            help_bar: Rect::default(),
        };
        m_term.draw(|f| {
            m_layout = render_app_shell(f, f.area(), &mono);
        })?;
        let m_buf = m_term.backend().buffer();
        assert_eq!(
            m_buf[(m_layout.sidebar.right(), m_layout.sidebar.y)].symbol(),
            "│"
        );
        assert_eq!(m_buf[(0, m_layout.status_strip.y - 1)].symbol(), "─");
        for cell in m_buf.content() {
            assert_eq!(cell.fg, Color::Reset);
            assert_eq!(cell.bg, Color::Reset);
        }
        Ok(())
    }

    #[test]
    fn too_small_paints_surface_base() -> Result<(), std::convert::Infallible> {
        let theme = Theme::from_preset(ThemePreset::Charm);
        let base_bg = theme
            .surface_base
            .unwrap_or_else(|| unreachable!("Charm has surface_base"));
        let mut terminal = Terminal::new(TestBackend::new(40, 10))?;
        terminal.draw(|f| {
            render_too_small(f, f.area(), "Too small", "Resize terminal", &theme);
        })?;
        assert_eq!(terminal.backend().buffer()[(0, 0)].bg, base_bg);
        Ok(())
    }
}
