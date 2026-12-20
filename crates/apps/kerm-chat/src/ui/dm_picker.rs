//! Centered filterable user search & DM creation modal (`/msg`).

use kerm_tui::{Theme, list_window};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    overlays::{FilterableModalSpec, render_filterable_picker_chrome},
    presence_dot,
    sidebar::truncate_to_width,
    spinner_glyph,
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, DmCandidate, DmPickerState},
};

/// Renders the `/msg` DM user picker modal centered over `area`.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState, picker: &DmPickerState) {
    let results_area = render_filterable_picker_chrome(
        frame,
        area,
        state,
        &FilterableModalSpec {
            size: (56, 18),
            title: &t!("dm_picker.title"),
            query: &picker.query,
            placeholder: &t!("dm_picker.placeholder"),
        },
        &[
            ("↑/↓", &t!("help.nav")),
            ("↵", &t!("dm_picker.open")),
            ("Esc", &t!("help_modal.close")),
        ],
    );
    let candidates = state.dm_picker_candidates(picker);
    if candidates.is_empty() {
        let text = if picker.loading {
            format!(
                "  {} {}",
                spinner_glyph(state.spinner_frame),
                t!("dm_picker.loading")
            )
        } else {
            format!("  {}", t!("dm_picker.empty"))
        };
        let line = Line::from(Span::styled(
            text,
            Style::default().fg(state.theme.text_muted),
        ));
        frame.render_widget(ratatui::widgets::Paragraph::new(line), results_area);
        return;
    }
    render_candidate_rows(frame, results_area, state, &candidates, picker.selected);
}

fn render_candidate_rows(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    candidates: &[DmCandidate<'_>],
    raw_selected: usize,
) {
    let selected = raw_selected.min(candidates.len().saturating_sub(1));
    let (start, end) = list_window(selected, candidates.len(), usize::from(area.height));
    let mut regions = state.layout.get();
    regions.overlay_list = area;
    regions.overlay_list_offset = start;
    state.layout.set(regions);

    let width = usize::from(area.width);
    let lines: Vec<Line<'static>> = candidates[start..end]
        .iter()
        .enumerate()
        .map(|(offset, candidate)| {
            let is_selected = start + offset == selected;
            dm_row_line(state, *candidate, is_selected, width, &state.theme)
        })
        .collect();
    frame.render_widget(ratatui::widgets::Paragraph::new(lines), area);
}

fn dm_row_line(
    state: &AppState,
    candidate: DmCandidate<'_>,
    selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let (dot, dot_color) = presence_dot(state.statuses.get(&candidate.user.id), theme);
    let base_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let muted_style = if selected {
        theme.selection_style()
    } else {
        Style::default().fg(theme.text_muted)
    };
    let self_suffix = state
        .is_me(candidate.user.id)
        .then(|| format!(" {}", t!("sidebar.self_dm_suffix")));
    let self_suffix_width = self_suffix.as_deref().map_or(0, |s| Span::raw(s).width());
    let tag = candidate
        .existing_dm_id
        .is_none()
        .then(|| format!("  {}", t!("switcher.new_dm")));
    let tag_width = tag.as_deref().map_or(0, |s| Span::raw(s).width());
    let prefix_width = Span::raw(marker).width() + Span::raw(dot).width() + 1;
    let body_budget = width.saturating_sub(prefix_width + self_suffix_width + tag_width);

    let display = sanitize_terminal_text(candidate.user.display_label());
    let handle = sanitize_terminal_text(&candidate.user.username);
    let mut spans = vec![
        Span::styled(marker.to_owned(), base_style),
        Span::styled(dot.to_owned(), Style::default().fg(dot_color)),
        Span::styled(" ".to_owned(), base_style),
    ];
    spans.extend(build_user_label_spans(
        &display,
        &handle,
        body_budget,
        base_style,
        muted_style,
    ));
    if let Some(suffix) = self_suffix {
        spans.push(Span::styled(suffix, muted_style));
    }
    if let Some(tag_text) = tag {
        spans.push(Span::styled(
            tag_text,
            Style::default().fg(theme.accent_secondary),
        ));
    }
    Line::from(spans)
}

fn build_user_label_spans(
    display: &str,
    handle: &str,
    budget: usize,
    base_style: Style,
    muted_style: Style,
) -> Vec<Span<'static>> {
    if display.eq_ignore_ascii_case(handle) {
        let text = truncate_to_width(&format!("@{handle}"), budget);
        return vec![Span::styled(text, base_style)];
    }
    let name = truncate_to_width(display, budget);
    let name_w = Span::raw(&name).width();
    let mut out = vec![Span::styled(name, base_style)];
    let rem = budget.saturating_sub(name_w);
    if rem >= 3 {
        let suffix = truncate_to_width(&format!(" @{handle}"), rem);
        out.push(Span::styled(suffix, muted_style));
    }
    out
}
