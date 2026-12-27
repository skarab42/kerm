//! Terminal rendering post-passes delegating VT100 line-tail clearing, split-pane
//! re-anchoring, and modal interior/border fixes to `kerm-tui`.

use std::io::Write;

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
    } else if !regions.messages.is_empty() && !regions.composer.is_empty() {
        regions.messages.union(regions.composer)
    } else {
        regions.messages
    };
    kerm_tui::collect_rect_line_tails(buf, rect, tails);
}

/// Encodes post-render OSC 8 hyperlink overlays from the active frame buffer before buffer swap.
pub(super) fn encode_osc8_overlays(buf: &Buffer, state: &AppState) -> Vec<u8> {
    if !state.osc8_hyperlinks || state.overlay != Overlay::None {
        return Vec::new();
    }
    let regions = state.hyperlink_regions.borrow();
    if regions.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let Err(err) = kerm_tui::write_osc8_overlays(&mut out, buf, &regions) {
        tracing::warn!(error = %err, "failed to encode OSC 8 hyperlink overlays");
        return Vec::new();
    }
    out
}

/// Writes pre-encoded OSC 8 hyperlink overlay bytes to `out` and flushes.
pub(super) fn flush_osc8_overlays(bytes: &[u8], out: &mut impl Write) {
    if bytes.is_empty() {
        return;
    }
    if let Err(err) = out.write_all(bytes).and_then(|()| out.flush()) {
        tracing::warn!(error = %err, "failed to flush OSC 8 hyperlink overlays");
    }
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend};

    use super::collect_frame_fixes;
    use crate::test_helpers::ready_general_state;

    #[test]
    fn collect_frame_fixes_includes_completion_slot_and_composer_rows_for_el_clearing()
    -> Result<(), std::convert::Infallible> {
        let (mut state, _ch_id) = ready_general_state();

        // Render with :ro (wide emoji completions in slot), then backspace to :r (slot blank).
        let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
        state.replace_composer_text(":ro");
        terminal.draw(|frame| crate::ui::draw(frame, &state))?;

        state.replace_composer_text(":r");
        let mut fixes = kerm_tui::FrameFixes::default();
        terminal.draw(|frame| {
            crate::ui::draw(frame, &state);
            fixes = collect_frame_fixes(frame.buffer_mut(), &state);
        })?;

        let regions = state.layout.get();
        let slot_y = regions.messages.bottom();
        let composer_text_y = regions.composer.y.saturating_add(1);
        // Surface-painted Charm rows must not emit destructive EL clears that wipe tonal bg.
        assert!(
            !fixes.line_tails.iter().any(|&(_, y)| y == slot_y),
            "painted surface slot row y={slot_y} must not emit EL clear, got {:?}",
            fixes.line_tails
        );
        assert!(
            !fixes.line_tails.iter().any(|&(_, y)| y == composer_text_y),
            "painted surface composer row y={composer_text_y} must not emit EL clear, got {:?}",
            fixes.line_tails
        );

        // In NO_COLOR / transparent mode (Color::Reset bg), EL tail clears are emitted.
        state.theme = kerm_tui::Theme::monochrome();
        state.replace_composer_text(":ro");
        terminal.draw(|frame| crate::ui::draw(frame, &state))?;
        state.replace_composer_text(":r");
        let mut mono_fixes = kerm_tui::FrameFixes::default();
        terminal.draw(|frame| {
            crate::ui::draw(frame, &state);
            mono_fixes = collect_frame_fixes(frame.buffer_mut(), &state);
        })?;
        let mono_regions = state.layout.get();
        let mono_slot_y = mono_regions.messages.bottom();
        let mono_composer_text_y = mono_regions.composer.y.saturating_add(1);
        assert!(
            mono_fixes.line_tails.iter().any(|&(_, y)| y == mono_slot_y),
            "expected EL tail clear on blank completion slot row y={mono_slot_y}, got {:?}",
            mono_fixes.line_tails
        );
        assert!(
            mono_fixes
                .line_tails
                .iter()
                .any(|&(_, y)| y == mono_composer_text_y),
            "expected EL tail clear on composer row y={mono_composer_text_y}, got {:?}",
            mono_fixes.line_tails
        );
        Ok(())
    }
}
