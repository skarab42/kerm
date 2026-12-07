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

/// Captured right-pane row cells to re-anchor with an explicit `MoveTo(divider_x, y)` whenever
/// the left chat column contains a wide/emoji glyph that may drift cursor position in terminals.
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
    collect_chat_line_tails(buf, state, tails);
    collect_split_reanchors(buf, state, reanchors);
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

/// Captures divider + right-pane cells on rows where the left chat column contains an emoji/wide
/// glyph, so an explicit `MoveTo` re-anchors the split divider against terminal width drift.
fn collect_split_reanchors(buf: &Buffer, state: &AppState, reanchors: &mut Vec<SplitRowReanchor>) {
    if state.thread.is_none() {
        return;
    }
    let regions = state.layout.get();
    let left = regions.messages;
    let right = regions.thread_area;
    if left.width == 0 || right.width == 0 || right.x <= left.x {
        return;
    }
    let divider_x = right.x.saturating_sub(1);
    for y in right.y..right.bottom() {
        if !row_has_emoji_or_wide(buf, left, y) {
            continue;
        }
        let clear_from_x = row_tail_start(buf, left, y).min(divider_x);
        let cells = (divider_x..right.right())
            .map(|x| (x, buf[(x, y)].clone()))
            .collect();
        reanchors.push(SplitRowReanchor {
            clear_from_x,
            y,
            cells,
        });
    }
}

/// Re-anchors split-pane divider + right-pane rows affected by left-column emoji width drift.
pub(super) fn flush_split_reanchors<B: Backend>(
    reanchors: &[SplitRowReanchor],
    backend: &mut B,
    out: &mut impl Write,
) {
    for row in reanchors {
        let _ = queue!(
            out,
            MoveTo(row.clear_from_x, row.y),
            Clear(ClearType::UntilNewLine)
        );
        let _ = out.flush();
        let iter = row.cells.iter().map(|(x, cell)| (*x, row.y, cell));
        let _ = backend.draw(iter);
        let _ = backend.flush();
    }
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

fn row_has_emoji_or_wide(buf: &Buffer, rect: Rect, y: u16) -> bool {
    (rect.x..rect.right()).any(|x| {
        buf[(x, y)].symbol().chars().any(|ch| {
            let cp = ch as u32;
            cp >= 0x2600 && !('\u{2500}'..='\u{257F}').contains(&ch)
        })
    })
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
