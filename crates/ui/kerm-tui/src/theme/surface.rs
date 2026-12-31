//! Surface-painting helpers for tonal background fills in Ratatui frames.

use ratatui::{
    Frame,
    buffer::Cell,
    layout::Rect,
    style::{Color, Modifier, Style},
};

use super::Theme;

const DARK_BACKDROP_RETAIN_PCT: u16 = 55;
const LIGHT_BACKDROP_RETAIN_PCT: u16 = 72;

fn dim_channel(channel: u8, retain_pct: u16) -> u8 {
    let scaled = (u16::from(channel) * retain_pct + 50) / 100;
    u8::try_from(scaled).unwrap_or(u8::MAX)
}

fn dim_rgb(r: u8, g: u8, b: u8, retain_pct: u16) -> Color {
    Color::Rgb(
        dim_channel(r, retain_pct),
        dim_channel(g, retain_pct),
        dim_channel(b, retain_pct),
    )
}

fn dim_cell(cell: &mut Cell, retain_pct: u16, fallback_bg: Option<Color>) {
    match cell.bg {
        Color::Rgb(r, g, b) => cell.bg = dim_rgb(r, g, b, retain_pct),
        Color::Reset => {
            if let Some(bg) = fallback_bg {
                cell.bg = bg;
            }
        }
        _ => {}
    }

    if let Color::Rgb(r, g, b) = cell.fg {
        cell.fg = dim_rgb(r, g, b, retain_pct);
    } else {
        cell.modifier.remove(Modifier::BOLD);
        cell.modifier.insert(Modifier::DIM);
    }
}

/// Dims the existing frame buffer across `area` to create a backdrop scrim behind centered modals.
///
/// - On RGB tonal themes, blends `Color::Rgb` foreground and background cells toward black
///   (retaining 55% luminance on dark themes and 72% on light themes). Cells with `Color::Reset`
///   background blend from [`Theme::surface_base`] when it is an RGB color to avoid undimmed holes.
/// - On transparent themes (`surface_base: None`), non-RGB ANSI foreground cells, and `NO_COLOR`
///   monochrome mode, preserves `Color::Reset` backgrounds and applies [`Modifier::DIM`] (stripping
///   [`Modifier::BOLD`]) instead of painting opaque RGB colors.
///
/// Safely clips `area` to the frame buffer bounds and is a no-op for zero-sized or out-of-bounds
/// rectangles.
pub fn dim_backdrop(frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    let buf = frame.buffer_mut();
    let clipped = area.intersection(buf.area);
    if clipped.width == 0 || clipped.height == 0 {
        return;
    }

    let retain_pct = if theme.is_light {
        LIGHT_BACKDROP_RETAIN_PCT
    } else {
        DARK_BACKDROP_RETAIN_PCT
    };
    let fallback_bg = match theme.surface_base {
        Some(Color::Rgb(r, g, b)) if !theme.monochrome => Some(dim_rgb(r, g, b, retain_pct)),
        _ => None,
    };

    for y in clipped.y..clipped.bottom() {
        for x in clipped.x..clipped.right() {
            let Some(cell) = buf.cell_mut((x, y)) else {
                continue;
            };
            if theme.monochrome {
                cell.modifier.remove(Modifier::BOLD);
                cell.modifier.insert(Modifier::DIM);
            } else {
                dim_cell(cell, retain_pct, fallback_bg);
            }
        }
    }
}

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
