//! Scrollable text and Markdown body rendering with bottom horizontal scrollbar for `MediaPreview`.

use kerm_tui::{
    MarkdownOptions, Theme, render_markdown_with_links, slice_styled_spans_horizontal,
    wrap_styled_spans,
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState},
};

use crate::{
    format::sanitize_multiline_text,
    state::{AppState, MediaPreviewContent},
};

struct PreviewRow {
    spans: Vec<Span<'static>>,
    scrollable: bool,
}

pub(super) fn render_text_body(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    content: &MediaPreviewContent,
) {
    let MediaPreviewContent::Text {
        raw,
        scroll,
        scroll_x,
        is_markdown,
    } = content
    else {
        return;
    };
    let safe = sanitize_multiline_text(raw);
    let view_w = usize::from(area.width);
    let (raw_rows, max_line_w) = build_preview_rows(&safe, *is_markdown, view_w, &state.theme);
    let max_scroll_x = u16::try_from(max_line_w.saturating_sub(view_w)).unwrap_or(u16::MAX);
    let show_hbar = max_scroll_x > 0 && area.height >= 2;
    let text_area = Rect {
        height: area.height.saturating_sub(u16::from(show_hbar)),
        ..area
    };
    let clamped_x = (*scroll_x).min(max_scroll_x);
    let visible_lines = slice_preview_lines(raw_rows, clamped_x, max_scroll_x, view_w);

    let total_rows = u16::try_from(visible_lines.len()).unwrap_or(u16::MAX);
    let max_scroll = total_rows.saturating_sub(text_area.height);
    let mut regions = state.layout.get();
    regions.overlay_max_scroll = max_scroll;
    regions.overlay_max_scroll_x = max_scroll_x;
    state.layout.set(regions);

    let para = Paragraph::new(visible_lines)
        .style(Style::default().fg(state.theme.text))
        .scroll(((*scroll).min(max_scroll), 0));
    frame.render_widget(para, text_area);

    if show_hbar {
        let bar_area = Rect {
            y: area.y.saturating_add(text_area.height),
            height: 1,
            ..area
        };
        render_preview_hscrollbar(frame, bar_area, clamped_x, max_scroll_x, &state.theme);
    }
}

fn slice_preview_lines(
    rows: Vec<PreviewRow>,
    scroll_x: u16,
    max_scroll_x: u16,
    view_w: usize,
) -> Vec<Line<'static>> {
    rows.into_iter()
        .map(|row| {
            if row.scrollable && max_scroll_x > 0 {
                Line::from(slice_styled_spans_horizontal(
                    &row.spans,
                    usize::from(scroll_x),
                    view_w,
                ))
            } else {
                Line::from(row.spans)
            }
        })
        .collect()
}

fn build_preview_rows(
    safe: &str,
    is_markdown: bool,
    view_w: usize,
    theme: &Theme,
) -> (Vec<PreviewRow>, usize) {
    if !is_markdown {
        let mut rows = Vec::new();
        let mut max_w = 0_usize;
        for line in safe.lines() {
            let span = Span::raw(line.to_owned());
            max_w = max_w.max(span.width());
            rows.push(PreviewRow {
                spans: vec![span],
                scrollable: true,
            });
        }
        return (rows, max_w);
    }
    let rendered = render_markdown_with_links(
        safe,
        theme,
        MarkdownOptions {
            compact_links: false,
            table_width: Some(u16::try_from(view_w).unwrap_or(u16::MAX)),
        },
    );
    let mut rows = Vec::new();
    let mut max_w = 0_usize;
    for line in rendered {
        let spans: Vec<Span<'static>> = line.spans.into_iter().map(|ls| ls.span).collect();
        if line.kind.is_non_wrapping() {
            let line_w: usize = spans.iter().map(Span::width).sum();
            max_w = max_w.max(line_w);
            rows.push(PreviewRow {
                spans,
                scrollable: true,
            });
        } else {
            for wrapped in wrap_styled_spans(spans, view_w) {
                rows.push(PreviewRow {
                    spans: wrapped,
                    scrollable: false,
                });
            }
        }
    }
    (rows, max_w)
}

fn render_preview_hscrollbar(
    frame: &mut Frame<'_>,
    area: Rect,
    scroll_x: u16,
    max_scroll_x: u16,
    theme: &Theme,
) {
    let (thumb_style, track_style) = if theme.monochrome {
        (
            Style::new().add_modifier(Modifier::BOLD),
            Style::new().add_modifier(Modifier::DIM),
        )
    } else {
        (
            Style::new().fg(theme.accent),
            Style::new().fg(theme.divider).add_modifier(Modifier::DIM),
        )
    };
    let scrollbar = Scrollbar::new(ScrollbarOrientation::HorizontalBottom)
        .thumb_symbol("━")
        .track_symbol(Some("─"))
        .begin_symbol(Some("◂"))
        .end_symbol(Some("▸"))
        .thumb_style(thumb_style)
        .track_style(track_style)
        .begin_style(thumb_style)
        .end_style(thumb_style);
    let mut sb_state = ScrollbarState::new(usize::from(max_scroll_x).saturating_add(1))
        .position(usize::from(scroll_x));
    frame.render_stateful_widget(scrollbar, area, &mut sb_state);
}
