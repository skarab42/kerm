//! Capped (truncated with `…`) Markdown rendering for compact permalink quote previews.

use kerm_tui::{
    LinkedSpan, MarkdownLine, render_markdown_with_links, slice_linked_spans_horizontal,
    truncate_to_width, wrap_linked_spans_detailed,
};
use ratatui::{style::Style, text::Span};

use super::{LinkedMarkdownOpts, RenderedLines, md_options, push_wrapped_row};
use crate::{format::prepare_chat_markdown, state::render_cache::CachedMarkdownEntry};

/// Renders Markdown (`raw`) capped to `max_lines` wrapped rows (with trailing `…` if truncated),
/// preserving OSC 8 link spans across rows.
pub(in crate::ui) fn append_capped_linked_markdown(
    out: &mut RenderedLines,
    prefix: &[Span<'static>],
    raw: &str,
    max_lines: usize,
    opts: LinkedMarkdownOpts<'_>,
) {
    if let Some(entry) = out.take_matching_entry(|cached| {
        matches!(
            cached,
            CachedMarkdownEntry::Capped {
                source,
                max_width,
                max_lines: cached_lines,
                ..
            } if source == raw && *max_width == opts.max_width && *cached_lines == max_lines
        )
    }) {
        if let CachedMarkdownEntry::Capped { ref rows, .. } = entry {
            emit_capped_rows(out, prefix, rows, opts.osc8_hyperlinks);
        }
        out.store_cache_entry(entry);
        return;
    }

    let rendered =
        render_markdown_with_links(&prepare_chat_markdown(raw), opts.theme, md_options(opts));
    let (mut wrapped_rows, truncated) = collect_capped_rows(rendered, max_lines, opts.max_width);
    if truncated && let Some((_, last_row)) = wrapped_rows.last_mut() {
        last_row.spans =
            append_ellipsis_within_width(std::mem::take(&mut last_row.spans), opts.max_width);
    }

    emit_capped_rows(out, prefix, &wrapped_rows, opts.osc8_hyperlinks);
    if out.has_post_cache() {
        out.record_and_store_cache_entry(CachedMarkdownEntry::Capped {
            source: raw.to_owned(),
            max_width: opts.max_width,
            max_lines,
            rows: wrapped_rows,
        });
    }
}

fn emit_capped_rows(
    out: &mut RenderedLines,
    prefix: &[Span<'static>],
    wrapped_rows: &[(usize, kerm_tui::WrappedLinkedRow)],
    osc8_hyperlinks: bool,
) {
    let prefix_width: usize = prefix.iter().map(Span::width).sum();
    let continuation_indent = " ".repeat(prefix_width);
    let mut prev_line_idx: Option<usize> = None;
    let mut active_link: Option<(String, u64)> = None;
    for (line_idx, row) in wrapped_rows {
        if prev_line_idx != Some(*line_idx) {
            active_link = None;
            prev_line_idx = Some(*line_idx);
        }
        push_wrapped_row(
            out,
            row,
            (prefix, &continuation_indent, prefix_width),
            osc8_hyperlinks,
            &mut active_link,
        );
    }
}

fn collect_capped_rows(
    rendered: Vec<MarkdownLine>,
    max_lines: usize,
    max_width: usize,
) -> (Vec<(usize, kerm_tui::WrappedLinkedRow)>, bool) {
    let mut wrapped_rows = Vec::new();
    for (line_idx, line) in rendered.into_iter().enumerate() {
        let rows = if line.kind.is_non_wrapping() {
            vec![kerm_tui::WrappedLinkedRow {
                spans: slice_linked_spans_horizontal(&line.spans, 0, max_width),
                hard_continuation: false,
            }]
        } else {
            wrap_linked_spans_detailed(line.spans, max_width)
        };
        for row in rows {
            if wrapped_rows.len() == max_lines {
                return (wrapped_rows, true);
            }
            wrapped_rows.push((line_idx, row));
        }
    }
    (wrapped_rows, false)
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
