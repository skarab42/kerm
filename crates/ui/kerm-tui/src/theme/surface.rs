//! Surface-painting helpers for tonal background fills in Ratatui frames.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
};

use super::Theme;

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

/// Returns the frameless input left accent bar glyph and style for the given focus state
/// (`"┃"` in `accent + BOLD` when focused; `"▎"` in `border_inactive`, with `DIM` in `NO_COLOR`,
/// when unfocused).
#[must_use]
pub fn input_accent_bar(focused: bool, theme: &Theme) -> (&'static str, Style) {
    if focused {
        (
            "┃",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )
    } else if theme.monochrome {
        (
            "▎",
            Style::default()
                .fg(theme.border_inactive)
                .add_modifier(Modifier::DIM),
        )
    } else {
        ("▎", Style::default().fg(theme.border_inactive))
    }
}

/// Paints a 1-column left accent bar (`glyph` with `style`) along `area.x` for `area.y..area.bottom()`.
pub(crate) fn paint_left_accent_column(
    frame: &mut Frame<'_>,
    area: Rect,
    glyph: &str,
    style: Style,
) {
    let buf = frame.buffer_mut();
    let clipped = area.intersection(buf.area);
    if clipped.width == 0 {
        return;
    }
    for y in clipped.y..clipped.bottom() {
        if let Some(cell) = buf.cell_mut((clipped.x, y)) {
            cell.set_symbol(glyph);
            cell.set_style(style);
        }
    }
}
