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

/// Single cell on a modal's right border captured for re-anchoring after `ECH`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BorderCell {
    /// Column index (0-indexed).
    pub x: u16,
    /// Row index (0-indexed).
    pub y: u16,
    /// Captured buffer cell (typically `│` with border style).
    pub cell: Cell,
}

/// Collected VT100 post-pass fixes for a single rendered frame.
#[derive(Debug, Default, Clone)]
pub struct FrameFixes {
    /// Full-width line-tail `EL` (`CSI K`) clears.
    pub line_tails: Vec<(u16, u16)>,
    /// Split-pane divider + right-pane re-anchors.
    pub split_reanchors: Vec<SplitRowReanchor>,
    /// Bounded modal interior `ECH` (`CSI <n> X`) clears.
    pub interior_clears: Vec<RectRowClear>,
    /// Modal right-border cells re-drawn after `ECH` so emoji rows never lose `│`.
    pub modal_borders: Vec<BorderCell>,
}

impl FrameFixes {
    /// Collects full-width line-tail clears (`EL`) for each row in `rect`.
    pub fn collect_line_tails(&mut self, buf: &Buffer, rect: Rect) {
        collect_rect_line_tails(buf, rect, &mut self.line_tails);
    }

    /// Collects split-pane divider + right-pane re-anchors; returns `true` when split is active.
    pub fn collect_split_reanchors(&mut self, buf: &Buffer, left: Rect, right: Rect) -> bool {
        collect_split_reanchors(buf, left, right, &mut self.split_reanchors)
    }

    /// Collects bounded interior `ECH` clears and right-border re-anchors for a bordered `modal`.
    pub fn collect_modal_fixes(&mut self, buf: &Buffer, modal: Rect) {
        if modal.width < 3 || modal.height < 3 {
            return;
        }
        let interior = Rect::new(
            modal.x.saturating_add(1),
            modal.y.saturating_add(1),
            modal.width.saturating_sub(2),
            modal.height.saturating_sub(2),
        );
        let right_x = modal.right().saturating_sub(1);
        for y in interior.y..interior.bottom() {
            let tail_x = row_tail_start(buf, interior, y);
            if tail_x < interior.right() {
                self.interior_clears.push(RectRowClear {
                    x: tail_x,
                    y,
                    count: interior.right() - tail_x,
                });
            }
            self.modal_borders.push(BorderCell {
                x: right_x,
                y,
                cell: buf[(right_x, y)].clone(),
            });
        }
    }

    /// Flushes all collected VT100 post-passes inside a synchronized update (`BSU`/`ESU`).
    pub fn flush<B: Backend>(&self, backend: &mut B, out: &mut impl Write)
    where
        B::Error: std::fmt::Display,
    {
        flush_line_tails(&self.line_tails, out);
        flush_split_reanchors(&self.split_reanchors, backend, out);
        flush_interior_clears(&self.interior_clears, out);
        flush_modal_borders(&self.modal_borders, backend);
    }
}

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

fn flush_modal_borders<B: Backend>(borders: &[BorderCell], backend: &mut B)
where
    B::Error: std::fmt::Display,
{
    if borders.is_empty() {
        return;
    }
    let iter = borders.iter().map(|b| (b.x, b.y, &b.cell));
    if let Err(err) = backend.draw(iter).and_then(|()| backend.flush()) {
        tracing::warn!(error = %err, "failed to redraw modal right borders");
    }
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
    use ratatui::{backend::TestBackend, buffer::Buffer, layout::Rect, style::Style};

    use super::{FrameFixes, RectRowClear, collect_rect_interior_clears, flush_interior_clears};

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
    fn modal_fixes_emit_bounded_ech_and_reanchor_right_border_on_emoji_rows() {
        let modal = Rect::new(1, 1, 10, 4);
        let mut buf = Buffer::empty(Rect::new(0, 0, 14, 6));
        for y in 2..4 {
            buf.set_string(1, y, "│", Style::default());
            buf.set_string(10, y, "│", Style::default());
        }
        buf.set_string(2, 2, "👍 ok", Style::default());
        buf.set_string(2, 3, "❤️", Style::default());

        let mut fixes = FrameFixes::default();
        fixes.collect_modal_fixes(&buf, modal);

        assert_eq!(
            fixes.interior_clears,
            vec![
                RectRowClear {
                    x: 7,
                    y: 2,
                    count: 3
                },
                RectRowClear {
                    x: 4,
                    y: 3,
                    count: 6
                },
            ]
        );
        assert_eq!(fixes.modal_borders.len(), 2);
        assert_eq!(fixes.modal_borders[0].x, 10);
        assert_eq!(fixes.modal_borders[0].y, 2);
        assert_eq!(fixes.modal_borders[0].cell.symbol(), "│");
        assert_eq!(fixes.modal_borders[1].x, 10);
        assert_eq!(fixes.modal_borders[1].y, 3);
        assert_eq!(fixes.modal_borders[1].cell.symbol(), "│");

        let mut backend = TestBackend::new(14, 6);
        let mut out = Vec::new();
        fixes.flush(&mut backend, &mut out);
        let emitted = String::from_utf8_lossy(&out);
        assert!(emitted.contains("\x1b[3X"), "expected ECH in {emitted:?}");
        assert!(emitted.contains("\x1b[6X"), "expected ECH in {emitted:?}");
        assert_eq!(backend.buffer()[(10, 2)].symbol(), "│");
        assert_eq!(backend.buffer()[(10, 3)].symbol(), "│");
    }

    #[test]
    fn frameless_painted_modal_emits_zero_destructive_ech_clears() {
        use ratatui::style::Color;

        let modal = Rect::new(1, 1, 10, 4);
        let mut buf = Buffer::empty(Rect::new(0, 0, 14, 6));
        let surface_bg = Color::Rgb(35, 38, 52);
        buf.set_style(modal, Style::default().bg(surface_bg));
        for y in modal.y..modal.bottom() {
            buf.set_string(modal.x, y, "┃", Style::default().bg(surface_bg));
        }
        buf.set_string(3, 2, "👍 ok", Style::default().bg(surface_bg));

        let mut fixes = FrameFixes::default();
        fixes.collect_modal_fixes(&buf, modal);
        assert!(
            fixes.interior_clears.is_empty(),
            "painted surface modal must emit zero ECH clears, got {:?}",
            fixes.interior_clears
        );
    }
}
