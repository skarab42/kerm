//! Terminal rendering post-passes delegating VT100 line-tail clearing, split-pane
//! re-anchoring, and modal interior/border fixes to `kerm-tui`.

use kerm_tui::FrameFixes;
use ratatui::buffer::Buffer;

use crate::state::{AppState, Overlay, Screen};

/// Captures line tails (`EL`), split-pane re-anchors, or modal interior `ECH` + right-border
/// re-anchors from the active frame buffer (must run inside `terminal.draw` before buffer swap).
pub(super) fn collect_frame_fixes(buf: &Buffer, state: &AppState) -> FrameFixes {
    let mut fixes = FrameFixes::default();
    if !matches!(state.screen, Screen::Chat) {
        return fixes;
    }
    if state.overlay != Overlay::None {
        fixes.collect_modal_fixes(buf, state.layout.get().overlay_modal);
        return fixes;
    }
    if state.thread.is_some() {
        let regions = state.layout.get();
        if fixes.collect_split_reanchors(buf, regions.messages, regions.thread_area) {
            return fixes;
        }
    }
    collect_chat_line_tails(buf, state, &mut fixes.line_tails);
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
