//! Shared modal geometry recording and single-line feedback row helpers.

use kerm_tui::truncate_to_width;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{format::sanitize_terminal_text, state::AppState};

/// Records `overlay_modal` outer bounds for outside-click dismissal hit-testing.
pub(in crate::ui) fn record_overlay_modal(state: &AppState, modal: Rect) {
    let mut regions = state.layout.get();
    regions.overlay_modal = modal;
    state.layout.set(regions);
}

/// Records modal outer/list hit-testing geometry for single-page list modals (offset `0`).
pub(in crate::ui) fn record_modal_list_regions(state: &AppState, modal: Rect, list: Rect) {
    record_overlay_modal(state, modal);
    record_overlay_list_window(state, list, 0);
}

/// Records `overlay_modal` outer bounds and clears list hit-test geometry until populated.
pub(in crate::ui) fn record_overlay_modal_reset_list(state: &AppState, modal: Rect) {
    let mut regions = state.layout.get();
    regions.overlay_modal = modal;
    regions.overlay_list = Rect::default();
    regions.overlay_list_offset = 0;
    regions.overlay_preview = Rect::default();
    regions.overlay_max_scroll = 0;
    state.layout.set(regions);
}

/// Records scrollable modal list bounds and first visible row offset for mouse hit-testing.
pub(in crate::ui) fn record_overlay_list_window(state: &AppState, list: Rect, offset: usize) {
    let regions = state.layout.get();
    state.layout.set(crate::state::LayoutRegions {
        overlay_list: list,
        overlay_list_offset: offset,
        ..regions
    });
}

/// Renders a single-line modal feedback row (submitting spinner or inline error message).
pub(in crate::ui) fn render_modal_feedback_row(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    submitting: Option<&str>,
    error: Option<(&str, &str)>,
) {
    let theme = &state.theme;
    let line = if let Some(label) = submitting {
        Line::from(Span::styled(
            format!("{} {label}", state.spinner_glyph()),
            Style::default().fg(theme.text_muted),
        ))
    } else if let Some((prefix, err)) = error {
        let clean = truncate_to_width(
            &format!("{prefix}{}", sanitize_terminal_text(err)),
            usize::from(area.width),
        );
        Line::from(Span::styled(
            clean,
            Style::default()
                .fg(theme.error)
                .add_modifier(Modifier::BOLD),
        ))
    } else {
        return;
    };
    frame.render_widget(Paragraph::new(line), area);
}
