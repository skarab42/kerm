//! VT100 render post-passes preventing `ConPTY`/`xterm.js` line-tail and split-divider artifacts.

use std::io::Write;

use crossterm::{
    cursor::MoveTo,
    queue,
    terminal::{Clear, ClearType},
};
use ratatui::{
    backend::Backend,
    buffer::{Buffer, Cell},
    layout::Rect,
    style::Color,
    text::Span,
};

/// Single-row interior clear (`CSI <count> X`) erasing trailing cells without touching borders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RectRowClear {
    /// Starting column (0-indexed) past the last non-blank cell on the row.
    pub x: u16,
    /// Row index (0-indexed).
    pub y: u16,
    /// Number of interior cells to erase up to the right edge of the interior rect.
    pub count: u16,
}

/// Captured right-pane row cells to re-anchor with an explicit `MoveTo` after clearing any
/// stranded or emoji-drifted characters between a left column and a split divider.
#[derive(Debug, Clone)]
pub struct SplitRowReanchor {
    clear_from_x: u16,
    y: u16,
    cells: Vec<(u16, Cell)>,
}

/// Computes `(tail_x, y)` past the last non-blank cell on each row of `rect`.
pub fn collect_rect_line_tails(buf: &Buffer, rect: Rect, tails: &mut Vec<(u16, u16)>) {
    for_each_row_tail(buf, rect, |tail_x, y| tails.push((tail_x, y)));
}

/// Computes interior trailing-cell clears (`x..rect.right()`) on each row of `rect`.
pub fn collect_rect_interior_clears(buf: &Buffer, rect: Rect, clears: &mut Vec<RectRowClear>) {
    for_each_row_tail(buf, rect, |x, y| {
        clears.push(RectRowClear {
            x,
            y,
            count: rect.right() - x,
        });
    });
}

fn for_each_row_tail(buf: &Buffer, rect: Rect, mut on_tail: impl FnMut(u16, u16)) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    for y in rect.y..rect.bottom() {
        let tail_x = row_tail_start(buf, rect, y);
        if tail_x < rect.right() {
            on_tail(tail_x, y);
        }
    }
}

/// Captures split-pane divider + right-pane rows so scrolling the left column or rendering wide
/// emojis never leaves ghost or shifted divider segments.
///
/// Returns `true` when split mode was active.
pub fn collect_split_reanchors(
    buf: &Buffer,
    left: Rect,
    right: Rect,
    reanchors: &mut Vec<SplitRowReanchor>,
) -> bool {
    if left.width == 0 || right.width == 0 || right.x <= left.x {
        return false;
    }
    let divider_x = right.x.saturating_sub(1);
    let left_col = Rect::new(left.x, right.y, left.width, right.height);
    for y in right.y..right.bottom() {
        let clear_from_x = row_tail_start(buf, left_col, y).min(divider_x);
        let right_end_x = row_tail_start(buf, right, y).max(divider_x.saturating_add(1));
        let cells = (divider_x..right_end_x.min(right.right()))
            .map(|x| (x, buf[(x, y)].clone()))
            .collect();
        reanchors.push(SplitRowReanchor {
            clear_from_x,
            y,
            cells,
        });
    }
    true
}

/// Re-anchors split-pane divider + right-pane rows with explicit `MoveTo` and `EL` (`\x1b[K`).
pub fn flush_split_reanchors<B: Backend>(
    reanchors: &[SplitRowReanchor],
    backend: &mut B,
    out: &mut impl Write,
) where
    B::Error: std::fmt::Display,
{
    if reanchors.is_empty() {
        return;
    }
    if let Err(err) = clear_split_rows(reanchors, out) {
        tracing::warn!(error = %err, "failed to clear split-pane reanchor rows");
    }
    if let Err(err) = redraw_split_rows(reanchors, backend) {
        tracing::warn!(error = %err, "failed to redraw split-pane reanchor rows");
    }
}

fn clear_split_rows(reanchors: &[SplitRowReanchor], out: &mut impl Write) -> std::io::Result<()> {
    for row in reanchors {
        queue!(
            out,
            MoveTo(row.clear_from_x, row.y),
            Clear(ClearType::UntilNewLine)
        )?;
    }
    out.flush()
}

fn redraw_split_rows<B: Backend>(
    reanchors: &[SplitRowReanchor],
    backend: &mut B,
) -> Result<(), B::Error> {
    for row in reanchors {
        let iter = row.cells.iter().map(|(x, cell)| (*x, row.y, cell));
        backend.draw(iter)?;
    }
    backend.flush()
}

/// Emits VT100 `EL` (`CSI K`) at each `(tail_x, y)` so `ConPTY`/`xterm.js` never leaves stranded
/// trailing characters after incremental scrolling, without clearing the screen or causing flicker.
pub fn flush_line_tails(tails: &[(u16, u16)], out: &mut impl Write) {
    if tails.is_empty() {
        return;
    }
    for &(tail_x, y) in tails {
        if let Err(err) = queue!(out, MoveTo(tail_x, y), Clear(ClearType::UntilNewLine)) {
            tracing::warn!(error = %err, row = y, "failed to queue line-tail clear");
        }
    }
    if let Err(err) = out.flush() {
        tracing::warn!(error = %err, "failed to flush line-tail clears");
    }
}

/// Emits ECMA-48 `ECH` (`CSI <n> X`) for each row clear so modal interiors wipe ghost characters
/// without disturbing surrounding borders.
pub fn flush_interior_clears(clears: &[RectRowClear], out: &mut impl Write) {
    if clears.is_empty() {
        return;
    }
    for clear in clears.iter().filter(|c| c.count > 0) {
        if let Err(err) = queue!(out, MoveTo(clear.x, clear.y))
            .and_then(|()| write!(out, "\x1b[{}X", clear.count))
        {
            tracing::warn!(error = %err, row = clear.y, "failed to write interior clear");
        }
    }
    if let Err(err) = out.flush() {
        tracing::warn!(error = %err, "failed to flush interior clears");
    }
}

/// Captured row cells to re-emit when a row mixes a VS16 (`U+FE0F`) emoji with a later wide glyph.
///
/// `ratatui::buffer::Buffer::diff` can skip cells that follow a VS16 trailing cell when the
/// previous frame held blank cells at those coordinates, so scrolling drops the next wide emoji
/// (upstream `ratatui#2357`, issue #51). Re-emitting the row bypasses the diff.
#[derive(Debug, Clone)]
pub struct Vs16RowRedraw {
    /// Row index (0-indexed).
    pub y: u16,
    /// First column to re-emit (the VS16 cell).
    pub x: u16,
    cells: Vec<(u16, Cell)>,
}

/// Captures rows of `rect` that hold a VS16 emoji followed by a wide glyph.
///
/// Returns `true` when at least one row was captured.
pub fn collect_vs16_rows(buf: &Buffer, rect: Rect, rows: &mut Vec<Vs16RowRedraw>) -> bool {
    if rect.width == 0 || rect.height == 0 {
        return false;
    }
    let before = rows.len();
    for y in rect.y..rect.bottom() {
        if let Some(x) = vs16_row_start(buf, rect, y) {
            let end_x = row_tail_start(buf, rect, y).max(x.saturating_add(1));
            let cells = (x..end_x).map(|cx| (cx, buf[(cx, y)].clone())).collect();
            rows.push(Vs16RowRedraw { y, x, cells });
        }
    }
    rows.len() > before
}

/// Re-emits captured VS16 rows with explicit `MoveTo` so the following wide glyph cannot be dropped.
pub fn flush_vs16_rows<B: Backend>(rows: &[Vs16RowRedraw], backend: &mut B, out: &mut impl Write)
where
    B::Error: std::fmt::Display,
{
    if rows.is_empty() {
        return;
    }
    if let Err(err) = clear_vs16_rows(rows, out) {
        tracing::warn!(error = %err, "failed to clear VS16 rows");
    }
    if let Err(err) = redraw_vs16_rows(rows, backend) {
        tracing::warn!(error = %err, "failed to redraw VS16 rows");
    }
}

fn clear_vs16_rows(rows: &[Vs16RowRedraw], out: &mut impl Write) -> std::io::Result<()> {
    for row in rows {
        queue!(out, MoveTo(row.x, row.y), Clear(ClearType::UntilNewLine))?;
    }
    out.flush()
}

fn redraw_vs16_rows<B: Backend>(rows: &[Vs16RowRedraw], backend: &mut B) -> Result<(), B::Error> {
    for row in rows {
        let iter = row.cells.iter().map(|(x, cell)| (*x, row.y, cell));
        backend.draw(iter)?;
    }
    backend.flush()
}

/// Returns the column of the first VS16 cell on `y` when a wide glyph follows it on that row.
fn vs16_row_start(buf: &Buffer, rect: Rect, y: u16) -> Option<u16> {
    let mut vs16_x = None;
    for x in rect.x..rect.right() {
        let cell = &buf[(x, y)];
        let width = u16::try_from(Span::raw(cell.symbol()).width())
            .unwrap_or(1)
            .max(1);
        if cell.symbol().contains('\u{fe0f}') {
            vs16_x = Some(x);
            continue;
        }
        if width > 1 && vs16_x.is_some() {
            return vs16_x;
        }
    }
    None
}

fn row_tail_start(buf: &Buffer, rect: Rect, y: u16) -> u16 {
    let mut tail_x = rect.x;
    for x in rect.x..rect.right() {
        let cell = &buf[(x, y)];
        let is_blank = cell.symbol() == " " && cell.bg == Color::Reset && cell.modifier.is_empty();
        if !is_blank {
            let cell_width = u16::try_from(Span::raw(cell.symbol()).width())
                .unwrap_or(1)
                .max(1);
            tail_x = tail_x.max(x.saturating_add(cell_width));
        }
    }
    tail_x.min(rect.right())
}

#[cfg(test)]
mod tests {
    use ratatui::{buffer::Buffer, layout::Rect, style::Style};

    use super::{
        RectRowClear, collect_rect_interior_clears, collect_vs16_rows, flush_interior_clears,
    };

    #[test]
    fn interior_clears_skip_trailing_wide_emoji_and_emit_ech_only() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 12, 1));
        // Interior is cols 1..10, right border '│' at col 10
        buf.set_string(2, 0, "👍", Style::default());
        buf.set_string(10, 0, "│", Style::default());

        let mut clears = Vec::new();
        collect_rect_interior_clears(&buf, Rect::new(1, 0, 9, 1), &mut clears);
        assert_eq!(
            clears,
            vec![RectRowClear {
                x: 4,
                y: 0,
                count: 6
            }]
        );

        let mut out = Vec::new();
        flush_interior_clears(&clears, &mut out);
        let emitted = String::from_utf8_lossy(&out);
        assert!(emitted.contains("\x1b[6X"), "expected ECH in {emitted:?}");
        assert!(!emitted.contains("\x1b[K"), "unexpected EL in {emitted:?}");
    }

    #[test]
    fn vs16_row_followed_by_wide_emoji_is_redrawn() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 12, 2));
        buf.set_string(0, 0, "\u{2764}\u{fe0f} 1  \u{1f4af} 1", Style::default());

        let mut rows = Vec::new();
        assert!(collect_vs16_rows(&buf, Rect::new(0, 0, 12, 2), &mut rows));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].y, 0);
        assert_eq!(rows[0].x, 0);
    }

    #[test]
    fn wide_emoji_without_vs16_is_not_redrawn() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 12, 1));
        buf.set_string(0, 0, "\u{1f44d} 1  \u{1f4af} 1", Style::default());

        let mut rows = Vec::new();
        assert!(!collect_vs16_rows(&buf, Rect::new(0, 0, 12, 1), &mut rows));
        assert!(rows.is_empty());
    }
}
