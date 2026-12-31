//! Markdown rendering with OSC 8 hyperlink span tracking across soft and hard wraps.

mod capped;
mod rendered;
mod wide;

use kerm_tui::{
    HyperlinkRegion, LinkedSpan, MarkdownOptions, Theme, WrappedLinkedRow, linked_spans_width,
    render_markdown_with_links, wrap_linked_spans_detailed,
};
use ratatui::{
    layout::Rect,
    text::{Line, Span},
};

use self::wide::append_non_wrapping_block;
pub(super) use self::{capped::append_capped_linked_markdown, rendered::RenderedLines};
use super::stream::LineWindow;
use crate::{
    format::prepare_chat_markdown,
    state::{
        LineLink, MessageRenderCache,
        render_cache::{CachedMarkdownBlock, CachedMarkdownEntry},
    },
};

/// Options for rendering prefixed Markdown into [`RenderedLines`].
#[derive(Clone, Copy)]
pub(super) struct LinkedMarkdownOpts<'a> {
    pub(super) suffix: &'a [Span<'static>],
    pub(super) max_width: usize,
    pub(super) theme: &'a Theme,
    pub(super) osc8_hyperlinks: bool,
    pub(super) code_line_numbers: bool,
    pub(super) scroll_x: u16,
    pub(super) active_scrollbar: bool,
}

fn md_options(opts: LinkedMarkdownOpts<'_>) -> MarkdownOptions {
    MarkdownOptions {
        compact_links: opts.osc8_hyperlinks,
        table_width: Some(u16::try_from(opts.max_width).unwrap_or(u16::MAX)),
        highlight_chat_tokens: true,
        code_line_numbers: opts.code_line_numbers,
    }
}

/// Renders Markdown (`raw`) with shortcodes, sanitization, wrapping, horizontal slicing for wide
/// tables/code blocks, and OSC 8 link tracking, prefixing every output row with `prefix`.
pub(super) fn append_linked_markdown(
    out: &mut RenderedLines,
    prefix: &[Span<'static>],
    raw: &str,
    opts: LinkedMarkdownOpts<'_>,
) {
    let suffix_text: Option<String> = (!opts.suffix.is_empty()).then(|| {
        opts.suffix
            .iter()
            .map(|s| s.content.as_ref())
            .collect::<String>()
    });
    if let Some(entry) = out.take_matching_entry(|cached| {
        matches!(
            cached,
            CachedMarkdownEntry::Full {
                source,
                max_width,
                suffix,
                ..
            } if source == raw && *max_width == opts.max_width && *suffix == suffix_text
        )
    }) {
        if let CachedMarkdownEntry::Full { ref blocks, .. } = entry {
            emit_cached_markdown_blocks(out, prefix, blocks, opts);
        }
        out.store_cache_entry(entry);
        return;
    }

    let blocks = build_cached_markdown_blocks(raw, opts);
    emit_cached_markdown_blocks(out, prefix, &blocks, opts);
    if out.has_post_cache() {
        out.record_and_store_cache_entry(CachedMarkdownEntry::Full {
            source: raw.to_owned(),
            max_width: opts.max_width,
            suffix: suffix_text,
            blocks,
        });
    }
}

fn build_cached_markdown_blocks(
    raw: &str,
    opts: LinkedMarkdownOpts<'_>,
) -> Vec<CachedMarkdownBlock> {
    let rendered =
        render_markdown_with_links(&prepare_chat_markdown(raw), opts.theme, md_options(opts));
    let mut blocks = Vec::new();
    let mut idx = 0_usize;
    while idx < rendered.len() {
        let kind = rendered[idx].kind;
        if kind.is_non_wrapping() {
            let mut end = idx + 1;
            while end < rendered.len() && rendered[end].kind == kind {
                end += 1;
            }
            let slice = &rendered[idx..end];
            let max_line_w = slice
                .iter()
                .map(|line| linked_spans_width(&line.spans))
                .max()
                .unwrap_or(0);
            let lines = slice.iter().map(|line| line.spans.clone()).collect();
            blocks.push(CachedMarkdownBlock::Wide { lines, max_line_w });
            if end == rendered.len() && !opts.suffix.is_empty() {
                blocks.push(CachedMarkdownBlock::SuffixLine(opts.suffix.to_vec()));
            }
            idx = end;
            continue;
        }

        let mut raw_spans = rendered[idx].spans.clone();
        if idx + 1 == rendered.len() && !opts.suffix.is_empty() {
            for tag in opts.suffix {
                raw_spans.push(LinkedSpan {
                    span: tag.clone(),
                    link_url: None,
                });
            }
        }
        blocks.push(CachedMarkdownBlock::Prose(wrap_linked_spans_detailed(
            raw_spans,
            opts.max_width,
        )));
        idx += 1;
    }
    blocks
}

fn emit_cached_markdown_blocks(
    out: &mut RenderedLines,
    prefix: &[Span<'static>],
    blocks: &[CachedMarkdownBlock],
    opts: LinkedMarkdownOpts<'_>,
) {
    let prefix_width: usize = prefix.iter().map(Span::width).sum();
    let continuation_indent = " ".repeat(prefix_width);
    for block in blocks {
        match block {
            CachedMarkdownBlock::Prose(rows) => {
                let mut active_link: Option<(String, u64)> = None;
                for row in rows {
                    push_wrapped_row(
                        out,
                        row,
                        (prefix, &continuation_indent, prefix_width),
                        opts.osc8_hyperlinks,
                        &mut active_link,
                    );
                }
            }
            CachedMarkdownBlock::Wide { lines, max_line_w } => {
                append_non_wrapping_block(out, prefix, prefix_width, (lines, *max_line_w), opts);
            }
            CachedMarkdownBlock::SuffixLine(tags) => {
                let mut spans = prefix.to_vec();
                spans.extend(tags.iter().cloned());
                out.push(Line::from(spans));
            }
        }
    }
}

pub(super) fn push_wrapped_row(
    out: &mut RenderedLines,
    row: &WrappedLinkedRow,
    prefix_info: (&[Span<'static>], &str, usize),
    collect_links: bool,
    active_link: &mut Option<(String, u64)>,
) {
    push_wrapped_row_spans(
        out,
        (&row.spans, row.hard_continuation),
        prefix_info,
        collect_links,
        active_link,
    );
}

pub(super) fn push_wrapped_row_spans(
    out: &mut RenderedLines,
    row: (&[LinkedSpan], bool),
    prefix_info: (&[Span<'static>], &str, usize),
    collect_links: bool,
    active_link: &mut Option<(String, u64)>,
) {
    let (row_spans, hard_continuation) = row;
    let (prefix, continuation_indent, prefix_width) = prefix_info;
    let mut spans = if hard_continuation {
        vec![Span::raw(continuation_indent.to_owned())]
    } else {
        prefix.to_vec()
    };
    let mut row_links = Vec::new();
    let mut col = prefix_width;

    for linked in row_spans {
        let span_w = linked.span.width();
        if collect_links {
            record_linked_span(
                out,
                &mut row_links,
                active_link,
                linked.link_url.as_deref(),
                (col, span_w),
            );
        }
        col = col.saturating_add(span_w);
        spans.push(linked.span.clone());
    }
    out.push_linked(Line::from(spans), row_links);
}

fn record_linked_span(
    out: &mut RenderedLines,
    row_links: &mut Vec<LineLink>,
    active_link: &mut Option<(String, u64)>,
    link_url: Option<&str>,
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
        Some((active_url, id)) if active_url == url => *id,
        _ => {
            let new_id = out.alloc_link_id();
            *active_link = Some((url.to_owned(), new_id));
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
            url: url.to_owned(),
        });
    }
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
