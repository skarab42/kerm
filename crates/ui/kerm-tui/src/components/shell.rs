//! Canonical 4-band frameless app shell (with 5-row fallback for transparent/`NO_COLOR`),
//! adaptive pane header height, sidebar brand header, and minimum-size guard.

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};

use crate::{
    Theme, clear_surface_rect, fill_surface, input_accent_bar, render_header_rule,
    render_horizontal_divider, render_vertical_divider, sanitize_terminal_text,
    theme::paint_left_accent_column, truncate_to_width,
};

/// Minimum terminal width supported by `kerm` TUIs before showing a resize notice.
pub const MIN_TERMINAL_WIDTH: u16 = 60;

/// Minimum terminal height supported by `kerm` TUIs before showing a resize notice.
pub const MIN_TERMINAL_HEIGHT: u16 = 16;

/// Returns the canonical pane header height for the given terminal height and theme:
/// - `3` rows (centered at `y + 1`) on surface-enabled themes when `total_height >= 26`
/// - `1` compact row on surface-enabled themes when `total_height < 26` (e.g. `80×24`)
/// - `2` rows (text + rule) in transparent or `NO_COLOR` modes.
#[must_use]
pub const fn header_height(total_height: u16, theme: &Theme) -> u16 {
    if theme.has_panel_surface() {
        if total_height >= 26 { 3 } else { 1 }
    } else {
        2
    }
}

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

/// Renders the canonical root frame, tonal surface fills, and footer band.
///
/// On surface-enabled themes (`theme.has_panel_surface()`), renders an edge-to-edge 2-part
/// vertical layout (body + 1-row bottom bar split at the sidebar boundary) with zero wasted seam
/// column. In transparent and `NO_COLOR` modes, preserves the classic 5-row layout with `│`/`─`
/// structural dividers.
pub fn render_app_shell(frame: &mut Frame<'_>, area: Rect, theme: &Theme) -> ShellLayout {
    fill_surface(frame, area, theme.surface_base);
    let sidebar_width = if area.width < 70 {
        (area.width / 3).clamp(16, 28)
    } else {
        28
    };
    if theme.has_panel_surface() {
        render_surface_shell(frame, area, sidebar_width, theme)
    } else {
        render_fallback_shell(frame, area, sidebar_width, theme)
    }
}

fn render_surface_shell(
    frame: &mut Frame<'_>,
    area: Rect,
    sidebar_width: u16,
    theme: &Theme,
) -> ShellLayout {
    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(10), Constraint::Length(1)])
        .split(area);
    let body_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(sidebar_width), Constraint::Min(24)])
        .split(root[0]);
    fill_surface(frame, body_cols[0], theme.surface_panel);
    let footer_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(sidebar_width), Constraint::Min(24)])
        .split(root[1]);
    ShellLayout {
        sidebar: body_cols[0],
        main: body_cols[1],
        status_strip: footer_cols[0],
        help_bar: footer_cols[1],
    }
}

fn render_fallback_shell(
    frame: &mut Frame<'_>,
    area: Rect,
    sidebar_width: u16,
    theme: &Theme,
) -> ShellLayout {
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

/// Prepares a pane header rectangle and returns the single text row to render into.
///
/// On surface-enabled themes, optionally clears and paints `area` with `surface_bg` and returns
/// the vertically centered row (`area.y + area.height / 2`). In transparent and `NO_COLOR` modes,
/// renders [`render_header_rule`] on row 1 and returns row 0.
pub fn prepare_pane_header(
    frame: &mut Frame<'_>,
    area: Rect,
    surface_bg: Option<Color>,
    focused: bool,
    theme: &Theme,
) -> Rect {
    if theme.has_panel_surface() {
        if surface_bg.is_some() {
            clear_surface_rect(frame, area, surface_bg);
        }
        return Rect::new(
            area.x,
            area.y.saturating_add(area.height / 2),
            area.width,
            area.height.min(1),
        );
    }
    if surface_bg.is_some() {
        clear_surface_rect(frame, area, theme.surface_base);
    }
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);
    render_header_rule(frame, rows[1], theme, focused);
    rows[0]
}

/// Renders the sidebar brand pill header (`  [ brand ]  subtitle`).
///
/// On surface-enabled themes, centers the brand line vertically on `area.y + area.height / 2`
/// without a horizontal rule and paints a left `┃` accent bar when focused. In transparent and
/// `NO_COLOR` modes, renders the classic 2-row header with [`render_header_rule`].
pub fn render_brand_header(
    frame: &mut Frame<'_>,
    area: Rect,
    header: (&str, &str),
    focused: bool,
    theme: &Theme,
) {
    let subtitle_style = Style::default().fg(theme.text).add_modifier(Modifier::BOLD);
    render_brand_header_with_subtitle_style(
        frame,
        area,
        (header.0, header.1, subtitle_style),
        focused,
        theme,
    );
}

/// Variant of [`render_brand_header`] that accepts a custom subtitle [`Style`] (e.g. accented
/// `--from-chat` return badge in `kerm-meet`).
pub fn render_brand_header_with_subtitle_style(
    frame: &mut Frame<'_>,
    area: Rect,
    header: (&str, &str, Style),
    focused: bool,
    theme: &Theme,
) {
    let (brand, subtitle, subtitle_style) = header;
    let text_row = prepare_pane_header(frame, area, None, focused, theme);

    let pill = Span::styled(format!(" {brand} "), theme.pill_style());
    let clean_sub = sanitize_terminal_text(subtitle);
    let budget = usize::from(text_row.width).saturating_sub(2 + pill.width() + 2 + 1);
    let trimmed = truncate_to_width(&clean_sub, budget);

    let line = Line::from(vec![
        Span::raw("  "),
        pill,
        Span::styled(format!("  {trimmed}"), subtitle_style),
    ]);
    frame.render_widget(Paragraph::new(line), text_row);

    if theme.has_panel_surface() && focused {
        let (glyph, style) = input_accent_bar(true, theme);
        paint_left_accent_column(frame, area, glyph, style);
    }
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

    use super::{
        ShellLayout, header_height, prepare_pane_header, render_app_shell, render_brand_header,
        render_too_small,
    };
    use crate::{Theme, ThemePreset};

    #[test]
    fn header_height_adapts_to_surface_and_terminal_height() {
        let charm = Theme::from_preset(ThemePreset::Charm);
        assert_eq!(header_height(24, &charm), 1);
        assert_eq!(header_height(25, &charm), 1);
        assert_eq!(header_height(26, &charm), 3);
        assert_eq!(header_height(36, &charm), 3);

        let mono = Theme::monochrome();
        assert_eq!(header_height(24, &mono), 2);
        assert_eq!(header_height(36, &mono), 2);

        let mut transparent = Theme::from_preset(ThemePreset::Charm);
        transparent.surface_panel = None;
        assert_eq!(header_height(24, &transparent), 2);
        assert_eq!(header_height(36, &transparent), 2);
    }

    #[test]
    fn app_shell_paints_edge_to_edge_surfaces_and_one_row_footer()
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

        // Zero wasted seam column: main starts flush at sidebar.right().
        assert_eq!(layout.main.x, layout.sidebar.right());
        assert_eq!(layout.sidebar.height, 23);
        assert_eq!(layout.main.height, 23);
        assert_eq!(buf[(layout.sidebar.x, layout.sidebar.y)].bg, panel_bg);
        assert_eq!(buf[(layout.main.x, layout.main.y)].bg, base_bg);

        // Minimal 1-row bottom bar aligned with sidebar/main boundary on surface_base.
        assert_eq!(layout.status_strip.y, 23);
        assert_eq!(layout.help_bar.y, 23);
        assert_eq!(layout.status_strip.width, layout.sidebar.width);
        assert_eq!(layout.help_bar.x, layout.main.x);
        assert_eq!(
            buf[(layout.status_strip.x, layout.status_strip.y)].bg,
            base_bg
        );
        assert_eq!(buf[(layout.help_bar.x, layout.help_bar.y)].bg, base_bg);
        Ok(())
    }

    #[test]
    fn brand_header_centers_vertically_and_paints_left_accent_when_focused()
    -> Result<(), std::convert::Infallible> {
        let theme = Theme::from_preset(ThemePreset::Charm);
        let mut terminal = Terminal::new(TestBackend::new(28, 3))?;
        terminal.draw(|f| {
            render_brand_header(f, f.area(), ("kerm-chat", "Acme"), true, &theme);
        })?;
        let buf = terminal.backend().buffer();
        let row1: String = (0..28).map(|x| buf[(x, 1)].symbol()).collect();
        assert!(row1.contains("kerm-chat"));
        assert!(row1.contains("Acme"));
        for y in 0..3 {
            assert_eq!(buf[(0, y)].symbol(), "┃");
        }
        assert_ne!(buf[(1, 2)].symbol(), "━");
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
    fn prepare_pane_header_zero_height_returns_contained_empty_rect()
    -> Result<(), std::convert::Infallible> {
        let theme = Theme::from_preset(ThemePreset::Charm);
        let mut terminal = Terminal::new(TestBackend::new(40, 10))?;
        let area = Rect::new(2, 3, 20, 0);
        let mut row = Rect::default();
        terminal.draw(|f| {
            row = prepare_pane_header(f, area, theme.surface_panel, true, &theme);
        })?;
        assert_eq!(row.height, 0);
        assert_eq!(row, area);
        assert!(row.y >= area.y && row.bottom() <= area.bottom());
        assert!(row.x >= area.x && row.right() <= area.right());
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
