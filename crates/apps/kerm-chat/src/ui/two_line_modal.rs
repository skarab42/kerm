//! Shared centered rounded 2-line list modal chrome (used by `/reminders` and `/pins`).

use kerm_tui::{Theme, render_modal_frame, truncate_to_width};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};

use super::{overlays::render_two_line_modal_rows, render_modal_footer, spinner_glyph};
use crate::{format::sanitize_terminal_text, state::AppState};

/// Display parameters for [`render_two_line_list_modal`].
pub(super) struct TwoLineListModalSpec<'a, T> {
    pub title: &'a str,
    pub loading: bool,
    pub loading_label: &'a str,
    pub empty_label: &'a str,
    pub center_empty: bool,
    pub error: Option<&'a str>,
    pub items: &'a [T],
    pub selected: usize,
    pub footer: &'a [(&'a str, &'a str)],
}

/// Renders a centered rounded 2-line list modal with loading spinner, empty/error states,
/// windowed rows, optional non-blocking bottom error line, and responsive keycap footer.
pub(super) fn render_two_line_list_modal<T>(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    spec: &TwoLineListModalSpec<'_, T>,
    append_item: impl FnMut(&mut Vec<Line<'static>>, &T, bool, usize),
) {
    let width = area.width.saturating_sub(4).min(76);
    let height = area.height.saturating_sub(4).min(20);
    let frame_areas = render_modal_frame(frame, area, (width, height), spec.title, &state.theme);

    let mut regions = state.layout.get();
    regions.overlay_modal = frame_areas.outer;
    state.layout.set(regions);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(3), Constraint::Length(1)])
        .split(frame_areas.inner);

    render_two_line_list_body(frame, chunks[0], state, spec, append_item);
    render_modal_footer(frame, chunks[1], spec.footer, state);
}

fn render_two_line_list_body<T>(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    spec: &TwoLineListModalSpec<'_, T>,
    append_item: impl FnMut(&mut Vec<Line<'static>>, &T, bool, usize),
) {
    if spec.loading {
        let spinner = spinner_glyph(kerm_tui::SpinnerFrame::Animated(state.spinner_frame));
        let msg = Line::from(Span::styled(
            format!("  {spinner} {}", spec.loading_label),
            Style::default().fg(state.theme.text_muted),
        ));
        frame.render_widget(Paragraph::new(msg), area);
        return;
    }

    if spec.items.is_empty() {
        render_list_empty_or_error(
            frame,
            area,
            state,
            (spec.empty_label, spec.center_empty),
            spec.error,
        );
        return;
    }

    let (list_area, error_area) = if spec.error.is_some() && area.height >= 4 {
        let split = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(2), Constraint::Length(1)])
            .split(area);
        (split[0], Some(split[1]))
    } else {
        (area, None)
    };

    render_two_line_modal_rows(
        frame,
        list_area,
        state,
        (spec.items, spec.selected),
        append_item,
    );

    if let (Some(err_area), Some(err)) = (error_area, spec.error) {
        let clean = sanitize_terminal_text(err);
        let truncated = truncate_to_width(&clean, usize::from(err_area.width).saturating_sub(2));
        let err_line = Line::from(Span::styled(
            format!("  {truncated}"),
            Style::default().fg(state.theme.error),
        ));
        frame.render_widget(Paragraph::new(err_line), err_area);
    }
}

fn render_list_empty_or_error(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    (empty_label, center_empty): (&str, bool),
    error: Option<&str>,
) {
    if let Some(err) = error {
        let line = Line::from(Span::styled(
            format!("  {}", sanitize_terminal_text(err)),
            Style::default().fg(state.theme.error),
        ));
        frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
        return;
    }
    let text = if center_empty {
        empty_label.to_owned()
    } else {
        format!("  {empty_label}")
    };
    let line = Line::from(Span::styled(
        text,
        Style::default().fg(state.theme.text_muted),
    ));
    if center_empty {
        let top_pad = area.height.saturating_sub(1) / 2;
        let target = Rect {
            y: area.y.saturating_add(top_pad),
            height: area.height.saturating_sub(top_pad),
            ..area
        };
        frame.render_widget(
            Paragraph::new(line)
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: false }),
            target,
        );
    } else {
        frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
    }
}

/// Appends a styled 2-line modal list row (`header` + `preview`) with `NO_COLOR`-safe selection.
pub(super) fn append_two_line_modal_row(
    out: &mut Vec<Line<'static>>,
    header: String,
    preview: String,
    (selected, muted_italic_preview): (bool, bool),
    theme: &Theme,
) {
    if selected {
        let sel = theme.selection_style();
        let preview_style = if muted_italic_preview {
            sel.add_modifier(Modifier::ITALIC)
        } else {
            sel
        };
        out.push(Line::from(vec![
            Span::styled("▎ ", sel.add_modifier(Modifier::BOLD)),
            Span::styled(header, sel.add_modifier(Modifier::BOLD)),
        ]));
        out.push(Line::from(vec![
            Span::styled("  ", sel),
            Span::styled(preview, preview_style),
        ]));
    } else {
        let preview_style = if muted_italic_preview {
            Style::default()
                .fg(theme.text_muted)
                .add_modifier(Modifier::ITALIC)
        } else {
            Style::default().fg(theme.text)
        };
        out.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(header, Style::default().fg(theme.text_muted)),
        ]));
        out.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(preview, preview_style),
        ]));
    }
}
