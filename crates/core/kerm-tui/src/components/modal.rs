//! Centered `BorderType::Rounded` modal frame and rectangle centering helper.

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Padding, Paragraph},
};

use crate::{Theme, build_help_bar_line, modal_footer_esc_rect};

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

/// Clears and renders a centered `BorderType::Rounded` modal frame with custom inner padding.
pub fn render_modal_frame_with_padding(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: ModalFrameSpec<'_>,
    theme: &Theme,
) -> ModalFrame {
    let outer = centered_rect(area, spec.size.0, spec.size.1);
    frame.render_widget(Clear, outer);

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

/// Content specification for [`render_picker_modal_shell`].
pub(crate) struct PickerShellSpec<'a> {
    pub(crate) size: (u16, u16),
    pub(crate) title: &'a str,
    pub(crate) lines: Vec<Line<'static>>,
    pub(crate) bindings: &'a [(&'a str, &'a str)],
}

/// Shared modal shell for simple list pickers (`/theme`, `/keymap`).
pub(crate) fn render_picker_modal_shell(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: PickerShellSpec<'_>,
    theme: &Theme,
) -> PickerShellLayout {
    let modal = render_modal_frame(frame, area, spec.size, spec.title, theme);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(3),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(modal.inner);

    frame.render_widget(Paragraph::new(spec.lines), chunks[0]);
    let cancel_btn = modal_footer_esc_rect(chunks[2], spec.bindings);
    let footer = build_help_bar_line(spec.bindings, theme);
    frame.render_widget(Paragraph::new(footer), chunks[2]);

    PickerShellLayout {
        modal: modal.outer,
        list: chunks[0],
        footer: chunks[2],
        cancel_btn,
    }
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend, layout::Rect, widgets::Padding};

    use super::{ModalFrame, ModalFrameSpec, render_modal_frame, render_modal_frame_with_padding};
    use crate::{Theme, ThemePreset};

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
}
