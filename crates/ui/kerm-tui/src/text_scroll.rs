//! Grapheme- and style-safe horizontal span slicing and inline horizontal scrollbar rendering.

#[cfg(test)]
mod tests;

use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use unicode_segmentation::UnicodeSegmentation;

use crate::{Theme, markdown::LinkedSpan};

/// Returns the total terminal display width of a slice of [`LinkedSpan`]s.
#[must_use]
pub fn linked_spans_width(spans: &[LinkedSpan]) -> usize {
    spans.iter().map(|ls| ls.span.width()).sum()
}

/// Slices a sequence of [`LinkedSpan`]s horizontally to the column window
/// `scroll_x..scroll_x + max_width`, preserving styles and hyperlink metadata.
///
/// Double-width graphemes (CJK, emoji) straddling the left or right viewport edge are replaced
/// with spaces in the same style so downstream column alignment never shifts.
#[must_use]
pub fn slice_linked_spans_horizontal(
    spans: &[LinkedSpan],
    scroll_x: usize,
    max_width: usize,
) -> Vec<LinkedSpan> {
    slice_spans_window(
        spans,
        (scroll_x, max_width),
        |ls| (ls.span.content.as_ref(), ls.span.style),
        |span, ls| LinkedSpan {
            span,
            link_url: ls.link_url.clone(),
        },
    )
}

/// Slices a sequence of styled Ratatui [`Span`]s horizontally to `scroll_x..scroll_x + max_width`,
/// preserving styles and replacing edge-straddling double-width graphemes with spaces.
#[must_use]
pub fn slice_styled_spans_horizontal(
    spans: &[Span<'static>],
    scroll_x: usize,
    max_width: usize,
) -> Vec<Span<'static>> {
    slice_spans_window(
        spans,
        (scroll_x, max_width),
        |s| (s.content.as_ref(), s.style),
        |span, _| span,
    )
}

fn slice_spans_window<T>(
    spans: &[T],
    window: (usize, usize),
    extract: impl Fn(&T) -> (&str, Style),
    build: impl Fn(Span<'static>, &T) -> T,
) -> Vec<T> {
    let (scroll_x, max_width) = window;
    if max_width == 0 || spans.is_empty() {
        return Vec::new();
    }
    let win_end = scroll_x.saturating_add(max_width);
    let mut col = 0_usize;
    let mut out = Vec::new();
    for item in spans {
        if col >= win_end {
            break;
        }
        let (text, style) = extract(item);
        let buf = slice_text_window(text, &mut col, scroll_x, win_end);
        if !buf.is_empty() {
            out.push(build(Span::styled(buf, style), item));
        }
    }
    out
}

fn slice_text_window(text: &str, col: &mut usize, win_start: usize, win_end: usize) -> String {
    let mut buf = String::new();
    for grapheme in text.graphemes(true) {
        if *col >= win_end {
            break;
        }
        let width = Span::raw(grapheme).width();
        if width == 0 {
            if *col >= win_start {
                buf.push_str(grapheme);
            }
            continue;
        }
        let next_col = col.saturating_add(width);
        if next_col <= win_start {
            *col = next_col;
            continue;
        }
        if *col < win_start {
            let visible = next_col.min(win_end).saturating_sub(win_start);
            push_spaces(&mut buf, visible);
        } else if next_col <= win_end {
            buf.push_str(grapheme);
        } else {
            let remaining = win_end.saturating_sub(*col);
            push_spaces(&mut buf, remaining);
        }
        *col = next_col;
    }
    buf
}

fn push_spaces(buf: &mut String, count: usize) {
    for _ in 0..count {
        buf.push(' ');
    }
}

/// Builds a compact single-row inline horizontal scrollbar (`◂ ━━━━──── ▸`) fitting `width`
/// display columns.
///
/// Uses [`Theme::accent`] when `active` is `true` and [`Theme::text_muted`] / [`Theme::divider`]
/// when inactive, omitting all colors in [`Theme::monochrome`] (`NO_COLOR`) mode.
#[must_use]
pub fn render_inline_hscrollbar(
    width: usize,
    scroll_x: u16,
    max_scroll_x: u16,
    active: bool,
    theme: &Theme,
) -> Line<'static> {
    if width < 5 {
        return Line::default();
    }
    let track_w = width - 4;
    let clamped = scroll_x.min(max_scroll_x);
    let total = width.saturating_add(usize::from(max_scroll_x));
    let thumb_w = track_w
        .saturating_mul(width)
        .checked_div(total)
        .unwrap_or(1)
        .clamp(1, track_w);
    let movable = track_w.saturating_sub(thumb_w);
    let max_u = usize::from(max_scroll_x);
    let thumb_pos = if max_u == 0 || movable == 0 {
        0
    } else {
        usize::from(clamped)
            .saturating_mul(movable)
            .saturating_add(max_u / 2)
            / max_u
    };

    let (thumb_style, track_style) = scrollbar_track_styles(active, theme);
    let left_style = scrollbar_arrow_style(clamped > 0, active, theme);
    let right_style = scrollbar_arrow_style(clamped < max_scroll_x, active, theme);

    let mut spans = Vec::with_capacity(5);
    spans.push(Span::styled("◂ ", left_style));
    if thumb_pos > 0 {
        spans.push(Span::styled("─".repeat(thumb_pos), track_style));
    }
    spans.push(Span::styled("━".repeat(thumb_w), thumb_style));
    let right_track = track_w.saturating_sub(thumb_pos.saturating_add(thumb_w));
    if right_track > 0 {
        spans.push(Span::styled("─".repeat(right_track), track_style));
    }
    spans.push(Span::styled(" ▸", right_style));
    Line::from(spans)
}

const fn scrollbar_track_styles(active: bool, theme: &Theme) -> (Style, Style) {
    if theme.monochrome {
        let thumb = if active {
            Style::new().add_modifier(Modifier::BOLD)
        } else {
            Style::new()
        };
        (thumb, Style::new().add_modifier(Modifier::DIM))
    } else {
        let thumb_fg = if active {
            theme.accent
        } else {
            theme.text_muted
        };
        (
            Style::new().fg(thumb_fg),
            Style::new().fg(theme.divider).add_modifier(Modifier::DIM),
        )
    }
}

const fn scrollbar_arrow_style(enabled: bool, active: bool, theme: &Theme) -> Style {
    if theme.monochrome {
        if enabled && active {
            Style::new().add_modifier(Modifier::BOLD)
        } else if enabled {
            Style::new()
        } else {
            Style::new().add_modifier(Modifier::DIM)
        }
    } else if !enabled {
        Style::new().fg(theme.divider)
    } else if active {
        Style::new().fg(theme.accent)
    } else {
        Style::new().fg(theme.text_muted)
    }
}
