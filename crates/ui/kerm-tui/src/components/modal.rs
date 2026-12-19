//! Centered `BorderType::Rounded` modal frame and rectangle centering helper.

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Padding, Paragraph},
};

use crate::{
    CommonGlobalAction, CommonKeymap, CommonNavAction, Theme, build_help_bar_line,
    modal_footer_key_rect,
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

/// Clears and renders a centered `BorderType::Rounded` modal frame with custom inner padding.
pub fn render_modal_frame_with_padding(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: ModalFrameSpec<'_>,
    theme: &Theme,
) -> ModalFrame {
    let outer = centered_rect(area, spec.size.0, spec.size.1);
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

/// Clears and renders a centered `BorderType::Rounded` modal frame using the default inner padding
/// (`Padding::new(2, 2, 1, 0)`).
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
            Constraint::Min(3),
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

fn picker_nav_cue(common: &CommonKeymap) -> Option<String> {
    let up = common.nav.primary_key(CommonNavAction::MoveUp);
    let down = common.nav.primary_key(CommonNavAction::MoveDown);
    let move_cue = match (up, down) {
        (Some(u), Some(d)) if u == "↑" && d == "↓" => Some("↑↓".to_owned()),
        (Some(u), Some(d)) => Some(format!("{u}/{d}")),
        (Some(u), None) => Some(u),
        (None, Some(d)) => Some(d),
        (None, None) => None,
    };
    let focus = common.global.primary_key(CommonGlobalAction::FocusNext);
    match (focus, move_cue) {
        (Some(f), Some(m)) => Some(format!("{f}/{m}")),
        (Some(f), None) => Some(f),
        (None, Some(m)) => Some(m),
        (None, None) => None,
    }
}

fn picker_footer_bindings<'a>(
    common: &CommonKeymap,
    labels: PickerFooterLabels<'a>,
) -> (Vec<(String, &'a str)>, Option<String>) {
    let mut bindings = Vec::with_capacity(3);
    if let Some(nav) = picker_nav_cue(common) {
        bindings.push((nav, labels.navigate));
    }
    if let Some(confirm) = common.nav.primary_key(CommonNavAction::Confirm) {
        bindings.push((confirm, labels.confirm));
    }
    let cancel_key = common
        .global
        .primary_key(CommonGlobalAction::Dismiss)
        .or_else(|| common.nav.primary_key(CommonNavAction::Cancel));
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
        assert!(rendered.contains(&format!("[Ctrl+Y] {confirm_label}")));
        assert!(rendered.contains(&format!("[Ctrl+G] {cancel_label}")));
        assert!(!rendered.contains("[Esc]"));
        assert!(!rendered.contains("[↵]"));
        assert_eq!(
            cancel_slice.as_deref(),
            Some(format!("[Ctrl+G] {cancel_label}").as_str())
        );

        let fallback_file = crate::KeymapFile::parse_toml(
            "[common.global]\ndismiss = []\n\
             [common.nav]\ncancel = \"q\"\n",
        );
        let fallback = CommonKeymap::load(crate::KeymapPreset::Default, &fallback_file);
        let (_, fallback_cancel) = render(&fallback)?;
        assert_eq!(
            fallback_cancel.as_deref(),
            Some(format!("[q] {cancel_label}").as_str())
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
        // 1px border on all sides + (left=2, right=2, top=1, bottom=0) padding
        assert_eq!(default_frame.inner, Rect::new(23, 9, 34, 7));

        assert_eq!(custom_frame.outer, Rect::new(20, 7, 40, 10));
        // 1px border on all sides + (left=2, right=2, top=0, bottom=0) padding
        assert_eq!(custom_frame.inner, Rect::new(23, 8, 34, 8));
        Ok(())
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
            buf.set_string(19, 7, "👀", bg_style);
            buf.set_string(19, 8, "🔥", bg_style);
            buf.set_string(19, 9, "中", bg_style);
            buf.set_string(19, 10, "x", bg_style);
            buf.set_string(19, 16, "👀", bg_style);
            modal = render_modal_frame(frame, area, (40, 10), "Search", &theme);
        })?;

        assert_eq!(modal.outer, Rect::new(20, 7, 40, 10));
        let buf = terminal.backend().buffer();
        for y in [7, 8, 9, 16] {
            let cell = &buf[(19, y)];
            assert_eq!(
                cell.symbol(),
                " ",
                "wide glyph at (19, {y}) must be cleared"
            );
            assert_eq!(cell.fg, Color::Yellow, "fg at (19, {y}) preserved");
            assert_eq!(cell.bg, Color::Blue, "bg at (19, {y}) preserved");
            assert_eq!(
                cell.modifier,
                Modifier::BOLD,
                "modifier at (19, {y}) preserved"
            );
        }
        assert_eq!(buf[(19, 10)].symbol(), "x");
        assert_eq!(buf[(19, 10)].fg, Color::Yellow);
        assert_eq!(buf[(19, 10)].bg, Color::Blue);
        assert_eq!(buf[(19, 10)].modifier, Modifier::BOLD);
        assert_eq!(buf[(20, 7)].symbol(), "╭");
        assert_eq!(buf[(20, 8)].symbol(), "│");
        assert_eq!(buf[(20, 9)].symbol(), "│");
        assert_eq!(buf[(20, 10)].symbol(), "│");
        assert_eq!(buf[(20, 16)].symbol(), "╰");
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
