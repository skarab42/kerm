//! Terminal rendering post-passes for universal VT100 line-tail clearing and split-pane re-anchoring.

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

use crate::state::{AppState, Overlay, Screen};

/// Captured right-pane row cells to re-anchor with an explicit `MoveTo` after clearing any
/// stranded or emoji-drifted characters between the left chat column and the split divider.
pub(super) struct SplitRowReanchor {
    clear_from_x: u16,
    y: u16,
    cells: Vec<(u16, Cell)>,
}

/// Captures `(tail_x, y)` line tails for `EL` (`\x1b[K`) and split-pane re-anchor rows from the
/// active frame buffer (must run inside `terminal.draw` before Ratatui swaps buffers).
pub(super) fn collect_frame_fixes(
    buf: &Buffer,
    state: &AppState,
    tails: &mut Vec<(u16, u16)>,
    reanchors: &mut Vec<SplitRowReanchor>,
) {
    if !matches!(state.screen, Screen::Chat) || state.overlay != Overlay::None {
        return;
    }
    if collect_split_reanchors(buf, state, reanchors) {
        return;
    }
    collect_chat_line_tails(buf, state, tails);
}

/// Computes `(tail_x, y)` past the last non-blank cell on each rightmost chat/thread row.
pub(super) fn collect_chat_line_tails(buf: &Buffer, state: &AppState, tails: &mut Vec<(u16, u16)>) {
    if !matches!(state.screen, Screen::Chat) || state.overlay != Overlay::None {
        return;
    }
    let regions = state.layout.get();
    let rect = if state.thread.is_some() {
        regions.thread_area
    } else {
        regions.messages
    };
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

/// Re-anchors every row of the split divider + right Thread pane so scrolling the left channel
/// or rendering wide emojis never leaves ghost or shifted divider segments.
///
/// Returns `true` when split mode was active (its `Clear(UntilNewLine)` also clears right-pane
/// line tails, so [`collect_chat_line_tails`] is not needed on the same rows).
fn collect_split_reanchors(
    buf: &Buffer,
    state: &AppState,
    reanchors: &mut Vec<SplitRowReanchor>,
) -> bool {
    if state.thread.is_none() {
        return false;
    }
    let regions = state.layout.get();
    let left = regions.messages;
    let right = regions.thread_area;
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
pub(super) fn flush_split_reanchors<B: Backend>(
    reanchors: &[SplitRowReanchor],
    backend: &mut B,
    out: &mut impl Write,
) {
    if reanchors.is_empty() {
        return;
    }
    for row in reanchors {
        let _ = queue!(
            out,
            MoveTo(row.clear_from_x, row.y),
            Clear(ClearType::UntilNewLine)
        );
        let _ = out.flush();
        let iter = row.cells.iter().map(|(x, cell)| (*x, row.y, cell));
        let _ = backend.draw(iter);
    }
    let _ = backend.flush();
}

/// Emits VT100 `EL` (`CSI K`) at each `(tail_x, y)` so `ConPTY`/`xterm.js` never leaves stranded
/// trailing characters after incremental scrolling, without clearing the screen or causing flicker.
pub(super) fn flush_line_tails(tails: &[(u16, u16)], out: &mut impl Write) {
    if tails.is_empty() {
        return;
    }
    for &(tail_x, y) in tails {
        let _ = queue!(out, MoveTo(tail_x, y), Clear(ClearType::UntilNewLine));
    }
    let _ = out.flush();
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
