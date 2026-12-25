//! Width-safe File Type Filter chip bar for the Search modal's Files tab.

use kerm_chat_core::search::FileTypeFilter;
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::state::AppState;

const ELLIPSIS_WIDTH: usize = 2;

/// Returns the localized chip label for a [`FileTypeFilter`].
pub(in crate::ui) fn filter_label(filter: FileTypeFilter) -> String {
    match filter {
        FileTypeFilter::All => t!("search.filter_all"),
        FileTypeFilter::Documents => t!("search.filter_docs"),
        FileTypeFilter::Spreadsheets => t!("search.filter_sheets"),
        FileTypeFilter::Presentations => t!("search.filter_slides"),
        FileTypeFilter::Code => t!("search.filter_code"),
        FileTypeFilter::Images => t!("search.filter_images"),
        FileTypeFilter::Audio => t!("search.filter_audio"),
        FileTypeFilter::Video => t!("search.filter_video"),
    }
    .into_owned()
}

/// Renders the horizontal file-type filter chips, windowing around `active` with `…` indicators
/// when all chips do not fit on one line, and returns their clickable [`Rect`]s.
pub(in crate::ui) fn render_file_filter_chips_rects(
    frame: &mut Frame<'_>,
    area: Rect,
    theme: &kerm_tui::Theme,
    active: FileTypeFilter,
) -> [Rect; 8] {
    if area.width == 0 || area.height == 0 {
        return [Rect::default(); 8];
    }
    let labels: Vec<String> = FileTypeFilter::ALL
        .iter()
        .map(|&f| format!(" {} ", filter_label(f)))
        .collect();
    let widths: Vec<usize> = labels
        .iter()
        .map(|s| Span::raw(s.as_str()).width())
        .collect();
    let active_idx = FileTypeFilter::ALL
        .iter()
        .position(|&f| f == active)
        .unwrap_or(0);
    let window = chip_window(&widths, active_idx, usize::from(area.width));
    let (line, chip_rects) = build_chip_line(area, &labels, &widths, (window, active_idx), theme);
    frame.render_widget(Paragraph::new(line), area);
    chip_rects
}

/// Renders the horizontal file-type filter chips and records clickable rects in
/// `LayoutRegions::search_file_chips`.
pub(super) fn render_file_filter_chips(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    active: FileTypeFilter,
) {
    let chip_rects = render_file_filter_chips_rects(frame, area, &state.theme, active);
    let mut regions = state.layout.get();
    regions.search_file_chips = chip_rects;
    state.layout.set(regions);
}

fn build_chip_line(
    area: Rect,
    labels: &[String],
    widths: &[usize],
    ((start, end), active_idx): ((usize, usize), usize),
    theme: &kerm_tui::Theme,
) -> (Line<'static>, [Rect; 8]) {
    let active_style = theme.badge_style(theme.accent);
    let muted_style = Style::default().fg(theme.text_muted);
    let mut spans = Vec::new();
    let mut chip_rects = [Rect::default(); 8];
    let mut x = area.x;

    if start > 0 {
        spans.push(Span::styled("… ", muted_style));
        x = x.saturating_add(u16::try_from(ELLIPSIS_WIDTH).unwrap_or(0));
    }
    for idx in start..=end {
        if idx > start {
            spans.push(Span::raw(" "));
            x = x.saturating_add(1);
        }
        let chip_w = u16::try_from(widths[idx]).unwrap_or(u16::MAX);
        let clamped_w = chip_w.min(area.right().saturating_sub(x));
        if clamped_w > 0 && idx < chip_rects.len() {
            chip_rects[idx] = Rect::new(x, area.y, clamped_w, 1);
        }
        let style = if idx == active_idx {
            active_style
        } else {
            muted_style
        };
        spans.push(Span::styled(labels[idx].clone(), style));
        x = x.saturating_add(chip_w);
    }
    if end + 1 < labels.len() {
        spans.push(Span::styled(" …", muted_style));
    }
    (Line::from(spans), chip_rects)
}

fn chip_window(widths: &[usize], active_idx: usize, max_width: usize) -> (usize, usize) {
    let total = window_total_width(widths, 0, widths.len().saturating_sub(1));
    if total <= max_width {
        return (0, widths.len().saturating_sub(1));
    }
    let mut start = active_idx;
    let mut end = active_idx;
    let mut expand_right = true;
    loop {
        let mut expanded = false;
        for _ in 0..2 {
            if expand_right && end + 1 < widths.len() {
                let candidate = window_total_width(widths, start, end + 1);
                if candidate <= max_width {
                    end += 1;
                    expanded = true;
                }
            } else if !expand_right && start > 0 {
                let candidate = window_total_width(widths, start - 1, end);
                if candidate <= max_width {
                    start -= 1;
                    expanded = true;
                }
            }
            expand_right = !expand_right;
        }
        if !expanded {
            break;
        }
    }
    (start, end)
}

fn window_total_width(widths: &[usize], start: usize, end: usize) -> usize {
    let chips: usize = widths[start..=end].iter().sum();
    let gaps = end.saturating_sub(start);
    let left_ellipsis = if start > 0 { ELLIPSIS_WIDTH } else { 0 };
    let right_ellipsis = if end + 1 < widths.len() {
        ELLIPSIS_WIDTH
    } else {
        0
    };
    chips + gaps + left_ellipsis + right_ellipsis
}
