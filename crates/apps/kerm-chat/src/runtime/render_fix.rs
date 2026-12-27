//! Terminal rendering post-passes delegating VT100 line-tail clearing, split-pane
//! re-anchoring, and modal interior/border fixes to `kerm-tui`.

use std::io::Write;

use kerm_tui::{FrameFixes, LineTail};
use ratatui::buffer::Buffer;

use crate::state::{AppState, Overlay, Screen};

/// Captures line tails (`EL`), split-pane re-anchors, or modal interior `ECH` + right-border
/// re-anchors from the active frame buffer (must run inside `terminal.draw` before buffer swap).
pub(super) fn collect_frame_fixes(buf: &Buffer, state: &AppState) -> FrameFixes {
    let mut fixes = FrameFixes::default();
    if !matches!(state.screen, Screen::Chat) {
        fixes.collect_line_tails(buf, buf.area);
        return fixes;
    }
    if state.overlay != Overlay::None {
        fixes.collect_modal_fixes(buf, state.layout.get().overlay_modal);
        return fixes;
    }
    if state.thread.is_some() {
        let regions = state.layout.get();
        if fixes.collect_split_reanchors(buf, regions.messages, regions.thread_area) {
            let below_y = regions.thread_area.bottom().min(buf.area.bottom());
            if below_y < buf.area.bottom() {
                fixes.collect_line_tails(
                    buf,
                    ratatui::layout::Rect::new(
                        buf.area.x,
                        below_y,
                        buf.area.width,
                        buf.area.bottom() - below_y,
                    ),
                );
            }
            return fixes;
        }
    }
    collect_chat_line_tails(buf, state, &mut fixes.line_tails);
    fixes
}

/// Computes `LineTail` past the last non-blank cell on each row of the active frame.
pub(super) fn collect_chat_line_tails(buf: &Buffer, state: &AppState, tails: &mut Vec<LineTail>) {
    if !matches!(state.screen, Screen::Chat) || state.overlay != Overlay::None {
        return;
    }
    kerm_tui::collect_rect_line_tails(buf, buf.area, tails);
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

    fn assert_slot_and_composer_tails(
        terminal: &mut Terminal<TestBackend>,
        state: &mut crate::state::AppState,
        slot_bg: ratatui::style::Color,
        composer_bg: ratatui::style::Color,
    ) -> Result<(), std::convert::Infallible> {
        state.replace_composer_text(":ro");
        terminal.draw(|frame| crate::ui::draw(frame, state))?;
        state.replace_composer_text(":r");
        let mut fixes = kerm_tui::FrameFixes::default();
        terminal.draw(|frame| {
            crate::ui::draw(frame, state);
            fixes = collect_frame_fixes(frame.buffer_mut(), state);
        })?;
        let regions = state.layout.get();
        let slot_y = regions.messages.bottom();
        let composer_text_y = regions.composer.y.saturating_add(1);
        assert!(
            fixes
                .line_tails
                .iter()
                .any(|t| t.y == slot_y && t.bg == slot_bg),
            "expected BCE EL tail clear on slot row y={slot_y}, got {:?}",
            fixes.line_tails
        );
        assert!(
            fixes
                .line_tails
                .iter()
                .any(|t| t.y == composer_text_y && t.bg == composer_bg),
            "expected BCE EL tail clear on composer row y={composer_text_y}, got {:?}",
            fixes.line_tails
        );
        Ok(())
    }

    #[test]
    fn collect_frame_fixes_includes_completion_slot_and_composer_rows_for_el_clearing()
    -> Result<(), std::convert::Infallible> {
        let (mut state, _ch_id) = ready_general_state();
        let mut terminal = Terminal::new(TestBackend::new(80, 24))?;

        let slot_bg = state
            .theme
            .surface_base
            .unwrap_or(ratatui::style::Color::Reset);
        let composer_bg = state
            .theme
            .surface_input
            .unwrap_or(ratatui::style::Color::Reset);
        assert_slot_and_composer_tails(&mut terminal, &mut state, slot_bg, composer_bg)?;

        state.theme = kerm_tui::Theme::monochrome();
        assert_slot_and_composer_tails(
            &mut terminal,
            &mut state,
            ratatui::style::Color::Reset,
            ratatui::style::Color::Reset,
        )?;
        Ok(())
    }
}
