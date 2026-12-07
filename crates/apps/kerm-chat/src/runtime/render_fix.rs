//! Terminal rendering post-passes delegating VT100 line-tail clearing and split-pane
//! re-anchoring to `kerm-tui`.

pub(super) use kerm_tui::{SplitRowReanchor, flush_line_tails, flush_split_reanchors};
use ratatui::buffer::Buffer;

use crate::state::{AppState, Overlay, Screen};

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
    if state.thread.is_some() {
        let regions = state.layout.get();
        if kerm_tui::collect_split_reanchors(buf, regions.messages, regions.thread_area, reanchors)
        {
            return;
        }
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
    kerm_tui::collect_rect_line_tails(buf, rect, tails);
}
