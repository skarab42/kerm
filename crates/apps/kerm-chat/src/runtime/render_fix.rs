//! Terminal rendering post-passes delegating VT100 line-tail clearing, split-pane
//! re-anchoring, and modal interior `ECH` clearing to `kerm-tui`.

use std::io::Write;

use kerm_tui::{
    RectRowClear, SplitRowReanchor, Vs16RowRedraw, flush_interior_clears, flush_line_tails,
    flush_split_reanchors, flush_vs16_rows,
};
use ratatui::{backend::Backend, buffer::Buffer, layout::Rect};

use crate::state::{AppState, Overlay, Screen};

/// Collected VT100 post-draw fixes for a single rendered frame.
#[derive(Debug, Default)]
pub(super) struct FrameFixes {
    pub(super) tails: Vec<(u16, u16)>,
    pub(super) reanchors: Vec<SplitRowReanchor>,
    pub(super) interior_clears: Vec<RectRowClear>,
    pub(super) vs16_rows: Vec<Vs16RowRedraw>,
}

impl FrameFixes {
    /// Flushes all collected post-draw terminal fixes inside the active synchronized frame.
    pub(super) fn flush<B: Backend>(&self, backend: &mut B, out: &mut impl Write)
    where
        B::Error: std::fmt::Display,
    {
        flush_split_reanchors(&self.reanchors, backend, out);
        flush_line_tails(&self.tails, out);
        flush_interior_clears(&self.interior_clears, out);
        flush_vs16_rows(&self.vs16_rows, backend, out);
    }
}

/// Captures line tails (`EL`), split-pane re-anchors, or modal interior `ECH` clears from the
/// active frame buffer (must run inside `terminal.draw` before Ratatui swaps buffers).
pub(super) fn collect_frame_fixes(buf: &Buffer, state: &AppState) -> FrameFixes {
    let mut fixes = FrameFixes::default();
    if !matches!(state.screen, Screen::Chat) {
        return fixes;
    }
    if state.overlay != Overlay::None {
        let modal = state.layout.get().overlay_modal;
        if modal.width > 2 && modal.height > 2 {
            let interior = Rect::new(modal.x + 1, modal.y + 1, modal.width - 2, modal.height - 2);
            kerm_tui::collect_rect_interior_clears(buf, interior, &mut fixes.interior_clears);
        }
        return fixes;
    }
    let regions = state.layout.get();
    kerm_tui::collect_vs16_rows(buf, regions.messages, &mut fixes.vs16_rows);
    if state.thread.is_some()
        && kerm_tui::collect_split_reanchors(
            buf,
            regions.messages,
            regions.thread_area,
            &mut fixes.reanchors,
        )
    {
        return fixes;
    }
    collect_chat_line_tails(buf, state, &mut fixes.tails);
    fixes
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
