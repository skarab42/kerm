//! VT100 render post-passes preventing `ConPTY`/`xterm.js` line-tail and split-divider artifacts.

mod flush;
#[cfg(test)]
mod tests;

use std::io::Write;

use ratatui::{
    backend::Backend,
    buffer::{Buffer, Cell},
    layout::Rect,
    style::Color,
    text::Span,
};

use self::flush::flush_modal_borders;
pub use self::flush::{flush_interior_clears, flush_line_tails, flush_split_reanchors};

/// Full-width line-tail clear (`MoveTo` + `SetBackgroundColor` + `EL`) preserving tonal surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineTail {
    /// Starting column (0-indexed) past the last non-blank cell on the row.
    pub x: u16,
    /// Row index (0-indexed).
    pub y: u16,
    /// Background color of the trailing blank run painted via BCE `EL`.
    pub bg: Color,
}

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
    /// Full-width line-tail `EL` (`CSI K`) clears with BCE background color.
    pub line_tails: Vec<LineTail>,
    /// Split-pane divider + right-pane re-anchors.
    pub split_reanchors: Vec<SplitRowReanchor>,
    /// Bounded modal interior `ECH` (`CSI <n> X`) clears with BCE background color.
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

    /// Collects bounded interior `ECH` clears and right-border re-anchors for `modal`, plus
    /// outer right-edge `EL` tails so resizing with an open modal never triggers `ConPTY` wrap.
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
            if let Some((tail_x, bg)) = row_tail(buf, interior, y) {
                self.interior_clears.push(RectRowClear {
                    x: tail_x,
                    y,
                    count: interior.right() - tail_x,
                    bg,
                });
            }
            self.modal_borders.push(BorderCell {
                x: right_x,
                y,
                cell: buf[(right_x, y)].clone(),
            });
        }
        collect_outer_modal_tails(buf, modal, &mut self.line_tails);
    }

    /// Resets painted trailing blank cells covered by `EL` line tails back to [`Cell::default`]
    /// before Ratatui flushes `buf` to the backend.
    ///
    /// Prevents Windows `ConPTY` from writing to column `width - 1`, suppressing `CUP(y + 1, 1)`,
    /// and causing xterm.js stair-stepping whenever an emoji's width differs between `ConPTY` and
    /// the host terminal. `Self::flush` immediately repaints those tails via BCE `EL` inside the
    /// same synchronized update (`BSU`/`ESU`).
    pub fn strip_tails(&self, buf: &mut Buffer) {
        let right = buf.area.right();
        let bottom = buf.area.bottom();
        for tail in self
            .line_tails
            .iter()
            .copied()
            .chain(self.split_reanchors.iter().filter_map(|r| r.right_tail))
        {
            if tail.bg == Color::Reset || tail.y >= bottom {
                continue;
            }
            for x in tail.x..right {
                buf[(x, tail.y)] = Cell::default();
            }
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
    /// Background color painted via BCE `ECH`.
    pub bg: Color,
}

/// Captured right-pane row cells to re-anchor with an explicit `MoveTo` after clearing any
/// stranded or emoji-drifted characters between a left column and a split divider.
#[derive(Debug, Clone)]
pub struct SplitRowReanchor {
    pub(super) clear_from_x: u16,
    pub(super) clear_bg: Color,
    pub(super) y: u16,
    pub(super) cells: Vec<(u16, Cell)>,
    pub(super) right_tail: Option<LineTail>,
}

/// Computes `LineTail` past the last non-blank cell on each row of `rect`.
pub fn collect_rect_line_tails(buf: &Buffer, rect: Rect, tails: &mut Vec<LineTail>) {
    for_each_row_tail(buf, rect, |x, y, bg| tails.push(LineTail { x, y, bg }));
}

/// Computes interior trailing-cell clears (`x..rect.right()`) on each row of `rect`.
pub fn collect_rect_interior_clears(buf: &Buffer, rect: Rect, clears: &mut Vec<RectRowClear>) {
    for_each_row_tail(buf, rect, |x, y, bg| {
        clears.push(RectRowClear {
            x,
            y,
            count: rect.right() - x,
            bg,
        });
    });
}

fn collect_outer_modal_tails(buf: &Buffer, modal: Rect, tails: &mut Vec<LineTail>) {
    let area = buf.area;
    for y in area.y..area.bottom() {
        let scan = if y >= modal.y && y < modal.bottom() {
            let x = modal.right().min(area.right());
            Rect::new(x, y, area.right().saturating_sub(x), 1)
        } else {
            Rect::new(area.x, y, area.width, 1)
        };
        if let Some((x, bg)) = row_tail(buf, scan, y)
            && bg != Color::Reset
        {
            tails.push(LineTail { x, y, bg });
        }
    }
}

fn for_each_row_tail(buf: &Buffer, rect: Rect, mut on_tail: impl FnMut(u16, u16, Color)) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    for y in rect.y..rect.bottom() {
        if let Some((tail_x, bg)) = row_tail(buf, rect, y) {
            on_tail(tail_x, y, bg);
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
        let (clear_from_x, clear_bg) = row_tail(buf, left_col, y)
            .map_or((divider_x, buf[(divider_x, y)].bg), |(x, bg)| {
                (x.min(divider_x), bg)
            });
        let right_tail = row_tail(buf, right, y).map(|(x, bg)| LineTail { x, y, bg });
        let right_end_x = right_tail
            .map_or_else(|| right.right(), |t| t.x)
            .max(divider_x.saturating_add(1));
        let cells = (divider_x..right_end_x.min(right.right()))
            .map(|x| (x, buf[(x, y)].clone()))
            .collect();
        reanchors.push(SplitRowReanchor {
            clear_from_x,
            clear_bg,
            y,
            cells,
            right_tail,
        });
    }
    true
}

/// Returns `(tail_x, tail_bg)` for the trailing blank run at the right edge of `rect` on row `y`.
fn row_tail(buf: &Buffer, rect: Rect, y: u16) -> Option<(u16, Color)> {
    if rect.width == 0 {
        return None;
    }
    let last_x = rect.right().saturating_sub(1);
    let last = &buf[(last_x, y)];
    if last.symbol() != " " || !last.modifier.is_empty() {
        return None;
    }
    let tail_bg = last.bg;
    let mut tail_x = last_x;
    while tail_x > rect.x {
        let prev = &buf[(tail_x - 1, y)];
        if prev.symbol() == " " && prev.bg == tail_bg && prev.modifier.is_empty() {
            tail_x -= 1;
        } else {
            break;
        }
    }
    if tail_x > rect.x {
        let prev_x = tail_x - 1;
        let prev_width = u16::try_from(Span::raw(buf[(prev_x, y)].symbol()).width())
            .unwrap_or(1)
            .max(1);
        tail_x = tail_x.max(prev_x.saturating_add(prev_width));
    }
    (tail_x < rect.right()).then_some((tail_x, tail_bg))
}
