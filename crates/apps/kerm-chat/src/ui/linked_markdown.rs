//! Markdown rendering with OSC 8 hyperlink span tracking across soft and hard wraps.

use kerm_tui::{
    HyperlinkRegion, LinkedSpan, Theme, WrappedLinkedRow, render_markdown_with_links,
    truncate_to_width, wrap_linked_spans_detailed,
};
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
};

use super::stream::LineWindow;
use crate::{
    format::prepare_chat_markdown,
    state::{LineLink, MessageRenderCache},
};

/// Accumulator of rendered stream lines paired with per-line clickable hyperlink metadata
/// and a monotonic link ID counter.
#[derive(Debug, Default)]
pub(super) struct RenderedLines {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) links: Vec<Vec<LineLink>>,
    next_link_id: u64,
}

impl RenderedLines {
    pub(super) const fn with_next_link_id(next_link_id: u64) -> Self {
        Self {
            lines: Vec::new(),
            links: Vec::new(),
            next_link_id,
        }
    }

    pub(super) const fn next_link_id(&self) -> u64 {
        self.next_link_id
    }

    pub(super) fn push(&mut self, line: Line<'static>) {
        self.lines.push(line);
        self.links.push(Vec::new());
    }

    pub(super) fn push_linked(&mut self, line: Line<'static>, links: Vec<LineLink>) {
        self.lines.push(line);
        self.links.push(links);
    }

    const fn alloc_link_id(&mut self) -> u64 {
        self.next_link_id = self.next_link_id.wrapping_add(1);
        self.next_link_id
    }
}

/// Options for rendering prefixed Markdown into [`RenderedLines`].
#[derive(Clone, Copy)]
pub(super) struct LinkedMarkdownOpts<'a> {
    pub(super) suffix: Option<&'a Span<'static>>,
    pub(super) max_width: usize,
    pub(super) theme: &'a Theme,
    pub(super) osc8_hyperlinks: bool,
}

/// Renders Markdown (`raw`) with shortcodes, sanitization, wrapping, and OSC 8 link tracking,
/// prefixing every output row with `prefix` (or spaces on hard-wrapped continuations).
pub(super) fn append_linked_markdown(
    out: &mut RenderedLines,
    prefix: &[Span<'static>],
    raw: &str,
    opts: LinkedMarkdownOpts<'_>,
) {
    let rendered = render_markdown_with_links(
        &prepare_chat_markdown(raw),
        opts.theme,
        opts.osc8_hyperlinks,
    );
    let last_idx = rendered.len().saturating_sub(1);
    let prefix_width: usize = prefix.iter().map(Span::width).sum();
    let continuation_indent = " ".repeat(prefix_width);

    for (idx, mut raw_spans) in rendered.into_iter().enumerate() {
        if idx == last_idx
            && let Some(tag) = opts.suffix
        {
            raw_spans.push(LinkedSpan {
                span: tag.clone(),
                link_url: None,
            });
        }
        let mut active_link: Option<(String, u64)> = None;
        for row in wrap_linked_spans_detailed(raw_spans, opts.max_width) {
            push_wrapped_row(
                out,
                row,
                (prefix, &continuation_indent, prefix_width),
                opts.osc8_hyperlinks,
                &mut active_link,
            );
        }
    }
}

/// Renders Markdown (`raw`) capped to `max_lines` wrapped rows (with trailing `…` if truncated),
/// preserving OSC 8 link spans across rows.
pub(super) fn append_capped_linked_markdown(
    out: &mut RenderedLines,
    prefix: &[Span<'static>],
    raw: &str,
    max_lines: usize,
    opts: LinkedMarkdownOpts<'_>,
) {
    let rendered = render_markdown_with_links(
        &prepare_chat_markdown(raw),
        opts.theme,
        opts.osc8_hyperlinks,
    );
    let (mut wrapped_rows, truncated) = collect_capped_rows(rendered, max_lines, opts.max_width);
    if truncated && let Some((_, last_row)) = wrapped_rows.last_mut() {
        last_row.spans =
            append_ellipsis_within_width(std::mem::take(&mut last_row.spans), opts.max_width);
    }

    let prefix_width: usize = prefix.iter().map(Span::width).sum();
    let continuation_indent = " ".repeat(prefix_width);
    let mut prev_line_idx: Option<usize> = None;
    let mut active_link: Option<(String, u64)> = None;
    for (line_idx, row) in wrapped_rows {
        if prev_line_idx != Some(line_idx) {
            active_link = None;
            prev_line_idx = Some(line_idx);
        }
        push_wrapped_row(
            out,
            row,
            (prefix, &continuation_indent, prefix_width),
            opts.osc8_hyperlinks,
            &mut active_link,
        );
    }
}

fn collect_capped_rows(
    rendered: Vec<Vec<LinkedSpan>>,
    max_lines: usize,
    max_width: usize,
) -> (Vec<(usize, WrappedLinkedRow)>, bool) {
    let mut wrapped_rows = Vec::new();
    for (line_idx, raw_spans) in rendered.into_iter().enumerate() {
        for row in wrap_linked_spans_detailed(raw_spans, max_width) {
            if wrapped_rows.len() == max_lines {
                return (wrapped_rows, true);
            }
            wrapped_rows.push((line_idx, row));
        }
    }
    (wrapped_rows, false)
}

fn push_wrapped_row(
    out: &mut RenderedLines,
    row: WrappedLinkedRow,
    prefix_info: (&[Span<'static>], &str, usize),
    collect_links: bool,
    active_link: &mut Option<(String, u64)>,
) {
    let (prefix, continuation_indent, prefix_width) = prefix_info;
    let mut spans = if row.hard_continuation {
        vec![Span::raw(continuation_indent.to_owned())]
    } else {
        prefix.to_vec()
    };
    let mut row_links = Vec::new();
    let mut col = prefix_width;

    for linked in row.spans {
        let span_w = linked.span.width();
        if collect_links {
            record_linked_span(
                out,
                &mut row_links,
                active_link,
                linked.link_url,
                (col, span_w),
            );
        }
        col = col.saturating_add(span_w);
        spans.push(linked.span);
    }
    out.push_linked(Line::from(spans), row_links);
}

fn record_linked_span(
    out: &mut RenderedLines,
    row_links: &mut Vec<LineLink>,
    active_link: &mut Option<(String, u64)>,
    link_url: Option<String>,
    bounds: (usize, usize),
) {
    let (col, span_w) = bounds;
    let Some(url) = link_url else {
        *active_link = None;
        return;
    };
    if span_w == 0 {
        return;
    }
    let id = match active_link.as_ref() {
        Some((active_url, id)) if *active_url == url => *id,
        _ => {
            let new_id = out.alloc_link_id();
            *active_link = Some((url.clone(), new_id));
            new_id
        }
    };
    let (Ok(col_u16), Ok(width_u16)) = (u16::try_from(col), u16::try_from(span_w)) else {
        return;
    };
    if let Some(prev) = row_links.last_mut()
        && prev.id == id
        && prev.col_offset.saturating_add(prev.width) == col_u16
    {
        prev.width = prev.width.saturating_add(width_u16);
    } else {
        row_links.push(LineLink {
            col_offset: col_u16,
            width: width_u16,
            id,
            url,
        });
    }
}

fn append_ellipsis_within_width(spans: Vec<LinkedSpan>, max_width: usize) -> Vec<LinkedSpan> {
    if max_width == 0 {
        return Vec::new();
    }
    let budget = max_width.saturating_sub(1);
    let mut out = Vec::with_capacity(spans.len() + 1);
    let mut used = 0_usize;
    let mut last_style = Style::default();

    for linked in spans {
        last_style = linked.span.style;
        let width = linked.span.width();
        if used + width <= budget {
            out.push(linked);
            used += width;
            continue;
        }
        let remaining = budget.saturating_sub(used);
        if remaining > 0 {
            let clipped = truncate_to_width(&format!("{} ", linked.span.content), remaining + 1);
            out.push(LinkedSpan {
                span: Span::styled(clipped, linked.span.style),
                link_url: linked.link_url,
            });
        } else {
            out.push(LinkedSpan {
                span: Span::styled("…", linked.span.style),
                link_url: None,
            });
        }
        return out;
    }

    out.push(LinkedSpan {
        span: Span::styled("…", last_style),
        link_url: None,
    });
    out
}

/// Projects cached [`LineLink`] runs from the visible viewport slice into screen-space
/// [`HyperlinkRegion`]s clamped to `area`.
pub(super) fn collect_visible_hyperlinks(
    cache: &MessageRenderCache,
    window: LineWindow,
    top_line: u16,
    area: Rect,
    out: &mut Vec<HyperlinkRegion>,
) {
    let top = u32::from(top_line);
    let height = u32::from(area.height);
    for line_idx in window.start..window.end {
        let Some(links) = cache.line_links.get(line_idx).filter(|l| !l.is_empty()) else {
            continue;
        };
        let Some(&line_top) = cache.line_offsets.get(line_idx) else {
            continue;
        };
        if line_top < top {
            continue;
        }
        let rel_row = line_top - top;
        if rel_row >= height {
            break;
        }
        if let Ok(rel_row_u16) = u16::try_from(rel_row) {
            push_projected_line_links(links, area.y.saturating_add(rel_row_u16), area, out);
        }
    }
}

fn push_projected_line_links(
    links: &[LineLink],
    row: u16,
    area: Rect,
    out: &mut Vec<HyperlinkRegion>,
) {
    let right = area.right();
    for link in links {
        let col = area.x.saturating_add(link.col_offset);
        if col >= right || link.width == 0 {
            continue;
        }
        let width = link.width.min(right.saturating_sub(col));
        if width > 0 {
            out.push(HyperlinkRegion {
                row,
                col,
                width,
                id: link.id,
                url: link.url.clone(),
            });
        }
    }
}
