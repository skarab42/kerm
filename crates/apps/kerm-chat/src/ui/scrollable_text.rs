//! Shared scrollable text/Markdown body rendering with bottom horizontal scrollbar for
//! document modals (`Overlay::MediaPreview` and `Overlay::InfoCard`).

use kerm_tui::{
    MarkdownOptions, ModalFrameSpec, Theme, highlight_code_lines, render_markdown_with_links,
    render_modal_frame_with_padding, slice_styled_spans_horizontal, wrap_styled_spans,
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Padding, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState},
};

use crate::{
    format::{prepare_chat_markdown, sanitize_multiline_text},
    state::{
        AppState,
        render_cache::{MediaPreviewTextCache, PreviewCacheKey, PreviewRow},
    },
};

/// Inputs for rendering a cached, vertically & horizontally scrollable text/Markdown body.
pub(super) struct ScrollableTextSpec<'a> {
    pub(super) cache: &'a MediaPreviewTextCache,
    pub(super) cache_key: PreviewCacheKey,
    pub(super) raw: &'a str,
    pub(super) filename: &'a str,
    pub(super) scroll: u16,
    pub(super) scroll_x: u16,
    pub(super) chat_markdown: bool,
}

struct VisibleTextWindow {
    lines: Vec<Line<'static>>,
    text_area: Rect,
    clamped_x: u16,
    max_scroll_x: u16,
    show_hbar: bool,
}

/// Renders the shared centered frameless document modal shell (`40..=96` × `14..=34`),
/// records `layout.overlay_modal`, and returns the inner content [`Rect`].
pub(super) fn render_document_modal_frame(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    state: &AppState,
) -> Rect {
    let max_w = area.width.saturating_sub(4).clamp(40, 96);
    let max_h = area.height.saturating_sub(2).clamp(14, 34);
    let modal = render_modal_frame_with_padding(
        frame,
        area,
        ModalFrameSpec {
            size: (max_w, max_h),
            padding: Padding::new(1, 1, 0, 0),
            title,
            border_style: None,
        },
        &state.theme,
    );
    let mut regions = state.layout.get();
    regions.overlay_modal = modal.outer;
    state.layout.set(regions);
    modal.inner
}

/// Renders a scrollable text or Markdown document inside `area`, updating
/// `layout.overlay_max_scroll` and `layout.overlay_max_scroll_x` and painting a bottom
/// horizontal scrollbar whenever wide blocks overflow `area.width`.
pub(super) fn render_scrollable_text(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    spec: &ScrollableTextSpec<'_>,
) {
    let view_w = usize::from(area.width);
    let window = spec.cache.with_rows(
        spec.cache_key,
        || {
            let safe = if spec.chat_markdown {
                prepare_chat_markdown(spec.raw)
            } else {
                sanitize_multiline_text(spec.raw)
            };
            build_text_rows(&safe, spec, view_w, &state.theme)
        },
        |rows, max_line_w| {
            compute_visible_window(rows, max_line_w, area, (spec.scroll, spec.scroll_x), state)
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
        render_hscrollbar(
            frame,
            bar_area,
            window.clamped_x,
            window.max_scroll_x,
            &state.theme,
        );
    }
}

/// Drops lowest-priority footer keycap pairs until the rendered help-bar line fits `max_width`.
pub(super) fn fit_footer_pairs(
    pairs: &mut Vec<(&str, &str)>,
    max_width: usize,
    drop_order: &[&str],
    theme: &Theme,
) {
    for &drop_key in drop_order {
        if kerm_tui::build_help_bar_line(pairs, theme).width() <= max_width {
            break;
        }
        if let Some(pos) = pairs.iter().position(|(key, _)| *key == drop_key) {
            pairs.remove(pos);
        }
    }
}

fn compute_visible_window(
    rows: &[PreviewRow],
    max_line_w: usize,
    area: Rect,
    (scroll, scroll_x): (u16, u16),
    state: &AppState,
) -> VisibleTextWindow {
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
    VisibleTextWindow {
        lines: slice_rows(&rows[start..end], clamped_x, max_scroll_x, view_w),
        text_area,
        clamped_x,
        max_scroll_x,
        show_hbar,
    }
}

fn slice_rows(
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

fn build_text_rows(
    safe: &str,
    spec: &ScrollableTextSpec<'_>,
    view_w: usize,
    theme: &Theme,
) -> (Vec<PreviewRow>, usize) {
    if !spec.cache_key.is_markdown {
        let highlighted = highlight_code_lines(safe, spec.filename, theme);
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
            code_line_numbers: spec.cache_key.code_line_numbers,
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

fn render_hscrollbar(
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
