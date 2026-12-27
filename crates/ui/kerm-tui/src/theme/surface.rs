//! Surface-painting helpers for tonal background fills in Ratatui frames.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
};

/// Fills `rect` with background `bg` when `Some(color)`, leaving cells untouched when `None`.
///
/// Safely clips `rect` to the frame buffer bounds and is a no-op for zero-sized or out-of-bounds
/// rectangles.
pub fn fill_surface(frame: &mut Frame<'_>, rect: Rect, bg: Option<Color>) {
    let Some(color) = bg else {
        return;
    };
    let buf = frame.buffer_mut();
    let clipped = rect.intersection(buf.area);
    if clipped.width == 0 || clipped.height == 0 {
        return;
    }
    buf.set_style(clipped, Style::new().bg(color));
}

/// Clears `rect` via [`crate::clear_overlay_rect`] (sanitizing any wide glyph overlapping its
/// left edge) and paints its tonal surface background via [`fill_surface`].
pub fn clear_surface_rect(frame: &mut Frame<'_>, rect: Rect, bg: Option<Color>) {
    crate::clear_overlay_rect(frame, rect);
    fill_surface(frame, rect, bg);
}
