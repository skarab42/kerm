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
};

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
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    for y in rect.y..rect.bottom() {
        let tail_x = row_tail_start(buf, rect, y);
        if tail_x < rect.right() {
            tails.push((tail_x, y));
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

fn row_tail_start(buf: &Buffer, rect: Rect, y: u16) -> u16 {
    let mut last_non_blank: Option<u16> = None;
    for x in rect.x..rect.right() {
        let cell = &buf[(x, y)];
        let is_blank = cell.symbol() == " " && cell.bg == Color::Reset && cell.modifier.is_empty();
        if !is_blank {
            last_non_blank = Some(x);
        }
    }
    last_non_blank.map_or(rect.x, |x| x.saturating_add(1))
}
