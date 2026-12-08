//! Centered `BorderType::Rounded` modal frame and rectangle centering helper.

use ratatui::{
    Frame,
    layout::Rect,
    text::Span,
    widgets::{Block, BorderType, Borders, Clear, Padding},
};

use crate::Theme;

/// Outer and inner rectangles returned by [`render_modal_frame`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModalFrame {
    /// Outer modal bounds (for outside-click dismissal hit-testing).
    pub outer: Rect,
    /// Padded inner content bounds.
    pub inner: Rect,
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

/// Clears and renders a centered `BorderType::Rounded` Charm modal frame.
pub fn render_modal_frame(
    frame: &mut Frame<'_>,
    area: Rect,
    size: (u16, u16),
    title: &str,
    theme: &Theme,
) -> ModalFrame {
    let outer = centered_rect(area, size.0, size.1);
    frame.render_widget(Clear, outer);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme.border_style(true))
        .padding(Padding::new(2, 2, 1, 0))
        .title(Span::styled(format!(" {title} "), theme.title_style(true)));
    let inner = block.inner(outer);
    frame.render_widget(block, outer);

    ModalFrame { outer, inner }
}
