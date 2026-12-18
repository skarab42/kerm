//! Non-wrapping wide block (GFM tables & fenced code blocks) horizontal slicing and inline
//! scrollbar emission for [`super::append_linked_markdown`].

use kerm_tui::{
    MarkdownLine, WrappedLinkedRow, linked_spans_width, render_inline_hscrollbar,
    slice_linked_spans_horizontal,
};
use ratatui::text::{Line, Span};

use super::{LinkedMarkdownOpts, RenderedLines, push_wrapped_row};

/// Inline horizontal scrollbar emitted within a single post's [`RenderedLines`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) struct RenderedScrollbar {
    /// Index into [`RenderedLines::lines`] where the scrollbar row was pushed.
    pub(in crate::ui) line_idx: usize,
    /// Left column offset where `◀ ` begins (after the left gutter prefix).
    pub(in crate::ui) start_col: u16,
    /// Display width of the scrollbar (`◀ ████░░░░ ▶`).
    pub(in crate::ui) width: u16,
    /// Maximum horizontal scroll offset for this overflowing block.
    pub(in crate::ui) max_scroll_x: u16,
}

/// Emits a contiguous non-wrapping block (`Table` or `CodeBlock`).
///
/// Blocks whose natural width fits within `opts.max_width` render directly with zero wrapping and
/// no scrollbar. Overflowing blocks are horizontally sliced at `opts.scroll_x` with the left
/// gutter pinned, followed by a single-row inline horizontal scrollbar.
pub(super) fn append_non_wrapping_block(
    out: &mut RenderedLines,
    prefix: &[Span<'static>],
    prefix_width: usize,
    block: &[MarkdownLine],
    opts: LinkedMarkdownOpts<'_>,
) {
    let max_line_w = block
        .iter()
        .map(|line| linked_spans_width(&line.spans))
        .max()
        .unwrap_or(0);
    if max_line_w <= opts.max_width {
        for line in block {
            let mut active_link = None;
            push_wrapped_row(
                out,
                WrappedLinkedRow {
                    spans: line.spans.clone(),
                    hard_continuation: false,
                },
                (prefix, "", prefix_width),
                opts.osc8_hyperlinks,
                &mut active_link,
            );
        }
        return;
    }

    let overflow = u16::try_from(max_line_w.saturating_sub(opts.max_width)).unwrap_or(u16::MAX);
    out.max_scroll_x = out.max_scroll_x.max(overflow);
    let clamped_scroll = opts.scroll_x.min(overflow);
    let scroll_usize = usize::from(clamped_scroll);

    for line in block {
        let sliced = slice_linked_spans_horizontal(&line.spans, scroll_usize, opts.max_width);
        let mut active_link = None;
        push_wrapped_row(
            out,
            WrappedLinkedRow {
                spans: sliced,
                hard_continuation: false,
            },
            (prefix, "", prefix_width),
            opts.osc8_hyperlinks,
            &mut active_link,
        );
    }

    push_inline_scrollbar(out, prefix, prefix_width, (clamped_scroll, overflow), opts);
}

fn push_inline_scrollbar(
    out: &mut RenderedLines,
    prefix: &[Span<'static>],
    prefix_width: usize,
    scroll: (u16, u16),
    opts: LinkedMarkdownOpts<'_>,
) {
    let (clamped_scroll, overflow) = scroll;
    let bar = render_inline_hscrollbar(
        opts.max_width,
        clamped_scroll,
        overflow,
        opts.active_scrollbar,
        opts.theme,
    );
    if !bar.spans.is_empty() {
        let line_idx = out.lines.len();
        let mut spans = prefix.to_vec();
        spans.extend(bar.spans);
        out.push(Line::from(spans));
        out.scrollbars.push(RenderedScrollbar {
            line_idx,
            start_col: u16::try_from(prefix_width).unwrap_or(0),
            width: u16::try_from(opts.max_width).unwrap_or(0),
            max_scroll_x: overflow,
        });
    }
}
