//! Centered frameless elevated modal frame (with rounded-border fallback) and centering helper.

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Padding, Paragraph},
};

use crate::{
    CommonKeymap, Theme, build_help_bar_line, clear_surface_rect, modal_cancel_key,
    modal_confirm_key, modal_footer_key_rect, modal_picker_nav_key, sanitize_terminal_text,
    truncate_to_width,
};

/// Outer and inner rectangles returned by [`render_modal_frame`] and
/// [`render_modal_frame_with_padding`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModalFrame {
    /// Outer modal bounds (for outside-click dismissal hit-testing).
    pub outer: Rect,
    /// Padded inner content bounds.
    pub inner: Rect,
}

/// Geometry, padding, title, and optional border style for [`render_modal_frame_with_padding`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModalFrameSpec<'a> {
    /// Maximum `(width, height)` of the centered modal frame.
    pub size: (u16, u16),
    /// Inner block padding.
    pub padding: Padding,
    /// Modal header title (rendered with surrounding spaces).
    pub title: &'a str,
    /// Optional custom border style; defaults to `theme.border_style(true)`.
    pub border_style: Option<Style>,
}

/// Computes a centered rectangle inside `area` clamped to `(max_width, max_height)`.
#[must_use]
pub fn centered_rect(area: Rect, max_width: u16, max_height: u16) -> Rect {
    let width = area.width.min(max_width);
    let height = area.height.min(max_height);
    let x = area.x.saturating_add(area.width.saturating_sub(width) / 2);
    let y = area
        .y
        .saturating_add(area.height.saturating_sub(height) / 2);
    Rect::new(x, y, width, height)
}

/// Clears `rect` and sanitizes wide glyphs overlapping its left edge.
///
/// Any 2-column-wide glyph (emoji or CJK character) at `(rect.x - 1, y)` has its right
/// continuation cell overwritten by the overlay; replacing that cell with `" "` (while
/// preserving its style) prevents the terminal from rendering the glyph over the overlay's left
/// border.
pub fn clear_overlay_rect(frame: &mut Frame<'_>, rect: Rect) {
    frame.render_widget(Clear, rect);
    let buf = frame.buffer_mut();
    let clipped = rect.intersection(buf.area);
    if clipped.width == 0 || clipped.height == 0 || clipped.x <= buf.area.x {
        return;
    }
    let left_x = clipped.x - 1;
    for y in clipped.y..clipped.bottom() {
        if let Some(cell) = buf.cell_mut((left_x, y))
            && Span::raw(cell.symbol()).width() > 1
        {
            cell.set_symbol(" ");
        }
    }
}

/// Dims the underlying backdrop across `area` via [`crate::dim_backdrop`], then clears and renders
/// a centered modal frame with custom inner padding.
///
/// Renders a frameless elevated surface with a full-height `┃` left accent bar when
/// [`Theme::has_elevated_surface`] is `true`, and falls back to `BorderType::Rounded` borders in
/// transparent or `NO_COLOR` modes.
pub fn render_modal_frame_with_padding(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: ModalFrameSpec<'_>,
    theme: &Theme,
) -> ModalFrame {
    crate::dim_backdrop(frame, area, theme);

    let outer = centered_rect(area, spec.size.0, spec.size.1);

    if theme.has_elevated_surface()
        && let Some(bg) = theme.surface_elevated
    {
        return render_frameless_modal_frame(frame, outer, spec, theme, bg);
    }

    clear_overlay_rect(frame, outer);

    let border_style = spec
        .border_style
        .unwrap_or_else(|| theme.border_style(true));
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(border_style)
        .padding(spec.padding)
        .title(Span::styled(
            format!(" {} ", spec.title),
            theme.title_style(true),
        ));
    let inner = block.inner(outer);
    frame.render_widget(block, outer);

    ModalFrame { outer, inner }
}

fn render_frameless_modal_frame(
    frame: &mut Frame<'_>,
    outer: Rect,
    spec: ModalFrameSpec<'_>,
    theme: &Theme,
    bg: ratatui::style::Color,
) -> ModalFrame {
    clear_surface_rect(frame, outer, Some(bg));

    let accent_fg = spec
        .border_style
        .and_then(|s| s.fg)
        .unwrap_or(theme.border_active);
    let accent_style = Style::default()
        .fg(accent_fg)
        .bg(bg)
        .add_modifier(Modifier::BOLD);
    crate::theme::paint_left_accent_column(frame, outer, "┃", accent_style);

    let top_pad = u16::from(outer.height >= 4);
    let title_y = outer.y.saturating_add(top_pad);
    let inner = frameless_modal_inner(outer, spec.padding);
    if title_y < outer.bottom() && inner.width > 0 {
        let clean = sanitize_terminal_text(spec.title);
        let trimmed = truncate_to_width(&clean, usize::from(inner.width));
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(trimmed, theme.title_style(true)))),
            Rect::new(inner.x, title_y, inner.width, 1),
        );
    }

    ModalFrame { outer, inner }
}

fn frameless_modal_inner(outer: Rect, padding: Padding) -> Rect {
    let top_pad = u16::from(outer.height >= 4);
    let top_inset = top_pad.saturating_add(1).saturating_add(padding.top);
    let bottom_inset = 1_u16.saturating_add(padding.bottom);
    Rect::new(
        outer
            .x
            .saturating_add(1)
            .saturating_add(padding.left)
            .min(outer.right()),
        outer.y.saturating_add(top_inset).min(outer.bottom()),
        outer
            .width
            .saturating_sub(2)
            .saturating_sub(padding.left)
            .saturating_sub(padding.right),
        outer
            .height
            .saturating_sub(top_inset)
            .saturating_sub(bottom_inset),
    )
}

/// Dims the underlying backdrop across `area`, then clears and renders a centered modal frame
/// using the default inner padding (`Padding::new(2, 2, 1, 0)`).
pub fn render_modal_frame(
    frame: &mut Frame<'_>,
    area: Rect,
    size: (u16, u16),
    title: &str,
    theme: &Theme,
) -> ModalFrame {
    render_modal_frame_with_padding(
        frame,
        area,
        ModalFrameSpec {
            size,
            padding: Padding::new(2, 2, 1, 0),
            title,
            border_style: None,
        },
        theme,
    )
}

/// Geometry returned by [`render_picker_modal_shell`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PickerShellLayout {
    pub(crate) modal: Rect,
    pub(crate) list: Rect,
    pub(crate) footer: Rect,
    pub(crate) cancel_btn: Option<Rect>,
}

/// Localized footer action labels for [`render_picker_modal_shell`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct PickerFooterLabels<'a> {
    pub(crate) navigate: &'a str,
    pub(crate) confirm: &'a str,
    pub(crate) cancel: &'a str,
    pub(crate) extra: Option<(&'a str, &'a str)>,
}

/// Content specification for [`render_picker_modal_shell`].
pub(crate) struct PickerShellSpec<'a> {
    pub(crate) size: (u16, u16),
    pub(crate) title: &'a str,
    pub(crate) lines: Vec<Line<'static>>,
    pub(crate) footer: PickerFooterLabels<'a>,
}

/// Shared modal shell for simple list pickers (`/theme`, `/keymap`).
pub(crate) fn render_picker_modal_shell(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: PickerShellSpec<'_>,
    (theme, common): (&Theme, &CommonKeymap),
) -> PickerShellLayout {
    let (owned_bindings, cancel_key) = picker_footer_bindings(common, spec.footer);
    let bindings: Vec<(&str, &str)> = owned_bindings
        .iter()
        .map(|(k, v)| (k.as_str(), *v))
        .collect();
    let footer_line = build_help_bar_line(&bindings, theme);
    let min_width = u16::try_from(footer_line.width())
        .unwrap_or(u16::MAX)
        .saturating_add(6);
    let modal_size = (spec.size.0.max(min_width).min(area.width), spec.size.1);
    let modal = render_modal_frame(frame, area, modal_size, spec.title, theme);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(modal.inner);

    frame.render_widget(Paragraph::new(spec.lines), chunks[0]);
    let cancel_btn = cancel_key
        .as_deref()
        .and_then(|key| modal_footer_key_rect(chunks[2], &bindings, key));
    frame.render_widget(Paragraph::new(footer_line), chunks[2]);

    PickerShellLayout {
        modal: modal.outer,
        list: chunks[0],
        footer: chunks[2],
        cancel_btn,
    }
}

fn picker_footer_bindings<'a>(
    common: &CommonKeymap,
    labels: PickerFooterLabels<'a>,
) -> (Vec<(String, &'a str)>, Option<String>) {
    let mut bindings = Vec::with_capacity(4);
    if let Some(nav) = modal_picker_nav_key(common) {
        bindings.push((nav, labels.navigate));
    }
    if let Some(confirm) = modal_confirm_key(common) {
        bindings.push((confirm, labels.confirm));
    }
    if let Some((key, action)) = labels.extra {
        bindings.push((key.to_owned(), action));
    }
    let cancel_key = modal_cancel_key(common);
    if let Some(cancel) = &cancel_key {
        bindings.push((cancel.clone(), labels.cancel));
    }
    (bindings, cancel_key)
}

#[cfg(test)]
pub(crate) mod tests {
    use ratatui::{
        Frame, Terminal,
        backend::TestBackend,
        layout::Rect,
        style::{Color, Modifier, Style},
        widgets::Padding,
    };

    use super::{
        ModalFrame, ModalFrameSpec, clear_overlay_rect, render_modal_frame,
        render_modal_frame_with_padding,
    };
    use crate::{CommonKeymap, Theme, ThemePreset};

    pub(crate) fn assert_picker_footer_overrides_and_unbinding(
        nav_label: &str,
        confirm_label: &str,
        cancel_label: &str,
        render: impl Fn(&CommonKeymap) -> Result<(String, Option<String>), std::convert::Infallible>,
    ) -> Result<(), std::convert::Infallible> {
        assert_picker_footer_custom(confirm_label, cancel_label, &render)?;
        assert_picker_footer_unbound(nav_label, confirm_label, cancel_label, &render)
    }

    fn assert_picker_footer_custom(
        confirm_label: &str,
        cancel_label: &str,
        render: &impl Fn(&CommonKeymap) -> Result<(String, Option<String>), std::convert::Infallible>,
    ) -> Result<(), std::convert::Infallible> {
        let custom_file = crate::KeymapFile::parse_toml(
            "[common.global]\ndismiss = \"Ctrl+G\"\n\
             [common.nav]\nconfirm = \"Ctrl+Y\"\ncancel = []\n",
        );
        let custom = CommonKeymap::load(crate::KeymapPreset::Default, &custom_file);
        let (rendered, cancel_slice) = render(&custom)?;
        assert!(rendered.contains(&format!("Ctrl+Y {confirm_label}")));
        assert!(rendered.contains(&format!("Ctrl+G {cancel_label}")));
        assert!(!rendered.contains(&format!("Esc {cancel_label}")));
        assert!(!rendered.contains(&format!("↵ {confirm_label}")));
        assert_eq!(
            cancel_slice.as_deref(),
            Some(format!("Ctrl+G {cancel_label}").as_str())
        );

        let fallback_file = crate::KeymapFile::parse_toml(
            "[common.global]\ndismiss = []\n\
             [common.nav]\ncancel = \"q\"\n",
        );
        let fallback = CommonKeymap::load(crate::KeymapPreset::Default, &fallback_file);
        let (_, fallback_cancel) = render(&fallback)?;
        assert_eq!(
            fallback_cancel.as_deref(),
            Some(format!("q {cancel_label}").as_str())
        );
        Ok(())
    }

    fn assert_picker_footer_unbound(
        nav_label: &str,
        confirm_label: &str,
        cancel_label: &str,
        render: &impl Fn(&CommonKeymap) -> Result<(String, Option<String>), std::convert::Infallible>,
    ) -> Result<(), std::convert::Infallible> {
        let unbound_file = crate::KeymapFile::parse_toml(
            "[common.global]\ndismiss = []\nfocus_next = []\n\
             [common.nav]\nmove_up = []\nmove_down = []\nconfirm = []\ncancel = []\n",
        );
        let unbound = CommonKeymap::load(crate::KeymapPreset::Default, &unbound_file);
        let (rendered, cancel_slice) = render(&unbound)?;
        assert_eq!(cancel_slice, None);
        assert!(!rendered.contains(nav_label));
        assert!(!rendered.contains(confirm_label));
        assert!(!rendered.contains(cancel_label));
        Ok(())
    }

    pub(crate) fn render_modal_test<T>(
        render: impl FnOnce(&mut Frame<'_>, Rect) -> (T, Option<Rect>),
    ) -> Result<(String, T, Option<String>), std::convert::Infallible> {
        let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
        let mut out = None;
        let _frame = terminal.draw(|frame| {
            out = Some(render(frame, frame.area()));
        })?;
        let (layout, cancel_btn) = out.unwrap_or_else(|| unreachable!("draw closure always runs"));
        let buf = terminal.backend().buffer();
        let mut rendered = String::new();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                rendered.push_str(buf[(x, y)].symbol());
            }
            rendered.push('\n');
        }
        let cancel_slice = cancel_btn.map(|rect| {
            (rect.x..rect.right())
                .map(|x| buf[(x, rect.y)].symbol())
                .collect::<String>()
        });
        Ok((rendered, layout, cancel_slice))
    }

    #[test]
    fn default_and_custom_padding_compute_expected_inner_rects()
    -> Result<(), std::convert::Infallible> {
        let theme = Theme::from_preset(ThemePreset::default());
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend)?;

        let mut default_frame = ModalFrame {
            outer: Rect::default(),
            inner: Rect::default(),
        };
        let mut custom_frame = ModalFrame {
            outer: Rect::default(),
            inner: Rect::default(),
        };

        let _frame = terminal.draw(|frame| {
            let area = frame.area();
            default_frame = render_modal_frame(frame, area, (40, 10), "Default", &theme);
            custom_frame = render_modal_frame_with_padding(
                frame,
                area,
                ModalFrameSpec {
                    size: (40, 10),
                    padding: Padding::new(2, 2, 0, 0),
                    title: "Custom",
                    border_style: None,
                },
                &theme,
            );
        })?;

        assert_eq!(default_frame.outer, Rect::new(20, 7, 40, 10));
        // 1px top pad + 1px title + 1px bottom margin + (left=2, right=2, top=1, bottom=0) padding
        assert_eq!(default_frame.inner, Rect::new(23, 10, 34, 6));

        assert_eq!(custom_frame.outer, Rect::new(20, 7, 40, 10));
        // 1px top pad + 1px title + 1px bottom margin + (left=2, right=2, top=0, bottom=0) padding
        assert_eq!(custom_frame.inner, Rect::new(23, 9, 34, 7));
        Ok(())
    }

    fn draw_frameless_spec(
        spec: ModalFrameSpec<'_>,
        theme: &Theme,
    ) -> Result<(ModalFrame, ratatui::buffer::Buffer, Color), std::convert::Infallible> {
        let expected_bg = theme
            .surface_elevated
            .unwrap_or_else(|| unreachable!("preset has surface_elevated"));
        let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
        let mut modal = ModalFrame {
            outer: Rect::default(),
            inner: Rect::default(),
        };
        terminal.draw(|frame| {
            modal = render_modal_frame_with_padding(frame, frame.area(), spec, theme);
        })?;
        Ok((modal, terminal.backend().buffer().clone(), expected_bg))
    }

    #[test]
    fn modal_frame_sanitizes_wide_glyphs_overlapping_left_border()
    -> Result<(), std::convert::Infallible> {
        let theme = Theme::from_preset(ThemePreset::default());
        let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
        let bg_style = Style::default()
            .fg(Color::Yellow)
            .bg(Color::Blue)
            .add_modifier(Modifier::BOLD);
        let mut modal = ModalFrame {
            outer: Rect::default(),
            inner: Rect::default(),
        };

        let _frame = terminal.draw(|frame| {
            let area = frame.area();
            let buf = frame.buffer_mut();
            for (y, sym) in [(7, "👀"), (8, "🔥"), (9, "中"), (10, "x"), (16, "👀")] {
                buf.set_string(19, y, sym, bg_style);
            }
            modal = render_modal_frame(frame, area, (40, 10), "Search", &theme);
        })?;

        assert_eq!(modal.outer, Rect::new(20, 7, 40, 10));
        let buf = terminal.backend().buffer();
        // Cells outside the modal have named ANSI fg/bg so the backdrop scrim strips BOLD and adds DIM.
        let expected_style = (Color::Yellow, Color::Blue, Modifier::DIM);
        for (y, expected_sym) in [(7, " "), (8, " "), (9, " "), (10, "x"), (16, " ")] {
            let cell = &buf[(19, y)];
            assert_eq!(cell.symbol(), expected_sym);
            assert_eq!((cell.fg, cell.bg, cell.modifier), expected_style);
        }
        let expected_bg = theme
            .surface_elevated
            .unwrap_or_else(|| unreachable!("default preset has surface_elevated"));
        for y in 7..17 {
            assert_eq!(buf[(20, y)].symbol(), "┃");
            assert_eq!(
                (buf[(20, y)].fg, buf[(20, y)].bg),
                (theme.border_active, expected_bg)
            );
            assert!(buf[(20, y)].modifier.contains(Modifier::BOLD));
            assert_eq!(buf[(59, y)].bg, expected_bg);
        }
        // Top padding row (outer.y = 7) is blank on surface_elevated; title sits at outer.y + 1 (8).
        for x in 23..57 {
            assert_eq!((buf[(x, 7)].symbol(), buf[(x, 7)].bg), (" ", expected_bg));
        }
        let title_row: String = (23..30).map(|x| buf[(x, 8)].symbol()).collect();
        assert!(title_row.starts_with("Search"), "got {title_row:?}");
        Ok(())
    }

    #[test]
    fn frameless_modal_respects_custom_border_style_accent() -> Result<(), std::convert::Infallible>
    {
        let theme = Theme::from_preset(ThemePreset::Kerm);
        let (modal, buf, expected_bg) = draw_frameless_spec(
            ModalFrameSpec {
                size: (40, 8),
                padding: Padding::new(2, 2, 1, 0),
                title: "Delete Channel",
                border_style: Some(Style::default().fg(theme.error)),
            },
            &theme,
        )?;
        for y in modal.outer.y..modal.outer.bottom() {
            assert_eq!(buf[(modal.outer.x, y)].symbol(), "┃");
            assert_eq!(buf[(modal.outer.x, y)].fg, theme.error);
            assert_eq!(buf[(modal.outer.x, y)].bg, expected_bg);
        }
        Ok(())
    }

    #[test]
    fn frameless_modal_title_truncates_to_inner_width_with_right_margin()
    -> Result<(), std::convert::Infallible> {
        let theme = Theme::from_preset(ThemePreset::Kerm);
        let padding = Padding::new(2, 2, 1, 0);
        let (modal, buf, expected_bg) = draw_frameless_spec(
            ModalFrameSpec {
                size: (30, 8),
                padding,
                title: "A Very Long Modal Title That Exceeds Inner Width By Far",
                border_style: None,
            },
            &theme,
        )?;
        let title_y = modal.outer.y + 1;
        // Row outer.y is clean top breathing padding on surface_elevated.
        for x in modal.inner.x..modal.outer.right() {
            assert_eq!(buf[(x, modal.outer.y)].symbol(), " ");
            assert_eq!(buf[(x, modal.outer.y)].bg, expected_bg);
        }
        let title_slice: String = (modal.inner.x..modal.inner.right())
            .map(|x| buf[(x, title_y)].symbol())
            .collect();
        assert!(
            title_slice.ends_with('…'),
            "expected title truncated to inner.width, got {title_slice:?}"
        );
        // Rightmost `1 + padding.right` cells on title_y remain blank on surface_elevated
        let margin_start = modal.outer.right().saturating_sub(1 + padding.right);
        assert_eq!(margin_start, modal.inner.right());
        for x in margin_start..modal.outer.right() {
            assert_eq!(buf[(x, title_y)].symbol(), " ");
            assert_eq!(buf[(x, title_y)].bg, expected_bg);
        }
        Ok(())
    }

    #[test]
    fn transparent_and_no_color_modals_fallback_to_rounded_borders()
    -> Result<(), std::convert::Infallible> {
        let mut transparent = Theme::from_preset(ThemePreset::Kerm);
        transparent.surface_elevated = None;
        let mut t_term = Terminal::new(TestBackend::new(80, 24))?;
        let mut t_modal = ModalFrame {
            outer: Rect::default(),
            inner: Rect::default(),
        };
        t_term.draw(|frame| {
            t_modal = render_modal_frame(frame, frame.area(), (40, 10), "Fallback", &transparent);
        })?;
        let t_buf = t_term.backend().buffer();
        assert_eq!(t_buf[(t_modal.outer.x, t_modal.outer.y)].symbol(), "╭");
        assert_eq!(t_buf[(t_modal.outer.x, t_modal.outer.y + 1)].symbol(), "│");
        assert_eq!(
            t_buf[(t_modal.outer.x, t_modal.outer.bottom() - 1)].symbol(),
            "╰"
        );

        let mono = Theme::monochrome();
        let mut m_term = Terminal::new(TestBackend::new(80, 24))?;
        let mut m_modal = ModalFrame {
            outer: Rect::default(),
            inner: Rect::default(),
        };
        m_term.draw(|frame| {
            m_modal = render_modal_frame(frame, frame.area(), (40, 10), "Mono", &mono);
        })?;
        let m_buf = m_term.backend().buffer();
        assert_eq!(m_buf[(m_modal.outer.x, m_modal.outer.y)].symbol(), "╭");
        assert_eq!(m_buf[(m_modal.outer.x, m_modal.outer.y + 1)].symbol(), "│");
        assert_eq!(
            m_buf[(m_modal.outer.x, m_modal.outer.bottom() - 1)].symbol(),
            "╰"
        );
        for cell in m_buf.content() {
            assert_eq!(cell.fg, Color::Reset);
            assert_eq!(cell.bg, Color::Reset);
        }
        Ok(())
    }

    #[test]
    fn clear_overlay_rect_handles_flush_left_zero_sized_and_out_of_bounds_rects()
    -> Result<(), std::convert::Infallible> {
        let mut terminal = Terminal::new(TestBackend::new(20, 6))?;
        let _frame = terminal.draw(|frame| {
            let area = frame.area();
            frame.buffer_mut().set_string(0, 0, "👀", Style::default());
            clear_overlay_rect(frame, Rect::new(0, 0, 10, 4));
            clear_overlay_rect(frame, Rect::new(5, 2, 0, 3));
            clear_overlay_rect(frame, Rect::new(5, 2, 4, 0));
            clear_overlay_rect(frame, Rect::new(30, 10, 5, 5));
            clear_overlay_rect(frame, area);
        })?;
        assert_eq!(terminal.backend().buffer()[(0, 0)].symbol(), " ");
        Ok(())
    }
}
