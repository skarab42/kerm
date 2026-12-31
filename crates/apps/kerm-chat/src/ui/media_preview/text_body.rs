//! Scrollable text and Markdown body rendering with bottom horizontal scrollbar for `MediaPreview`.

use kerm_tui::{
    MarkdownOptions, Theme, highlight_code_lines, render_markdown_with_links,
    slice_styled_spans_horizontal, wrap_styled_spans,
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
    state::{
        AppState, MediaPreviewContent, MediaPreviewState,
        render_cache::{PreviewCacheKey, PreviewRow},
    },
};

struct VisiblePreviewWindow {
    lines: Vec<Line<'static>>,
    text_area: Rect,
    clamped_x: u16,
    max_scroll_x: u16,
    show_hbar: bool,
}

pub(super) fn render_text_body(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    preview: &MediaPreviewState,
) {
    let MediaPreviewContent::Text {
        raw,
        scroll,
        scroll_x,
        is_markdown,
        ..
    } = &preview.content
    else {
        return;
    };
    let view_w = usize::from(area.width);
    let key = PreviewCacheKey {
        request_id: preview.request_id,
        width: view_w,
        theme: state.theme,
        is_markdown: *is_markdown,
    };
    let window = preview.text_cache.with_rows(
        key,
        || {
            let safe = sanitize_multiline_text(raw);
            build_preview_rows(&safe, &preview.title, *is_markdown, view_w, &state.theme)
        },
        |rows, max_line_w| {
            compute_visible_window(rows, max_line_w, area, (*scroll, *scroll_x), state)
        },
    );

    let para = Paragraph::new(window.lines).style(Style::default().fg(state.theme.text));
    frame.render_widget(para, window.text_area);

    if window.show_hbar {
        let bar_area = Rect {
            y: area.y.saturating_add(window.text_area.height),
            height: 1,
            ..area
        };
        render_preview_hscrollbar(
            frame,
            bar_area,
            window.clamped_x,
            window.max_scroll_x,
            &state.theme,
        );
    }
}

fn compute_visible_window(
    rows: &[PreviewRow],
    max_line_w: usize,
    area: Rect,
    (scroll, scroll_x): (u16, u16),
    state: &AppState,
) -> VisiblePreviewWindow {
    let view_w = usize::from(area.width);
    let max_scroll_x = u16::try_from(max_line_w.saturating_sub(view_w)).unwrap_or(u16::MAX);
    let show_hbar = max_scroll_x > 0 && area.height >= 2;
    let text_area = Rect {
        height: area.height.saturating_sub(u16::from(show_hbar)),
        ..area
    };
    let total_rows = u16::try_from(rows.len()).unwrap_or(u16::MAX);
    let max_scroll = total_rows.saturating_sub(text_area.height);
    let clamped_y = scroll.min(max_scroll);
    let clamped_x = scroll_x.min(max_scroll_x);

    let mut regions = state.layout.get();
    regions.overlay_max_scroll = max_scroll;
    regions.overlay_max_scroll_x = max_scroll_x;
    state.layout.set(regions);

    let start = usize::from(clamped_y).min(rows.len());
    let end = start
        .saturating_add(usize::from(text_area.height))
        .min(rows.len());
    VisiblePreviewWindow {
        lines: slice_preview_lines(&rows[start..end], clamped_x, max_scroll_x, view_w),
        text_area,
        clamped_x,
        max_scroll_x,
        show_hbar,
    }
}

fn slice_preview_lines(
    rows: &[PreviewRow],
    scroll_x: u16,
    max_scroll_x: u16,
    view_w: usize,
) -> Vec<Line<'static>> {
    rows.iter()
        .map(|row| {
            if row.scrollable && max_scroll_x > 0 {
                Line::from(slice_styled_spans_horizontal(
                    &row.spans,
                    usize::from(scroll_x),
                    view_w,
                ))
            } else {
                Line::from(row.spans.clone())
            }
        })
        .collect()
}

fn build_preview_rows(
    safe: &str,
    filename: &str,
    is_markdown: bool,
    view_w: usize,
    theme: &Theme,
) -> (Vec<PreviewRow>, usize) {
    if !is_markdown {
        let highlighted = highlight_code_lines(safe, filename, theme);
        let mut rows = Vec::with_capacity(highlighted.len());
        let mut max_w = 0_usize;
        for spans in highlighted {
            let line_w: usize = spans.iter().map(Span::width).sum();
            max_w = max_w.max(line_w);
            rows.push(PreviewRow {
                spans,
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
            highlight_chat_tokens: false,
            code_line_numbers: false,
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
