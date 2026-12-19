//! Structural line classification (prose vs GFM table vs code block) and readable table-width
//! heuristics for [`super::render_markdown_with_links`].

use ratatui::{style::Style, text::Line};

use super::{MarkdownLineKind, RawSpan};

/// Minimum readable column width (including padding and border) below which a multi-column GFM
/// table switches to natural width + horizontal scrolling instead of squeezing cells.
const MIN_READABLE_TABLE_COL_WIDTH: usize = 15;

pub(super) fn should_unconstrain_tables(
    lines: &[Line<'_>],
    border_style: Style,
    budget: usize,
) -> bool {
    lines.iter().any(|line| {
        let first = line
            .spans
            .iter()
            .find(|s| !s.content.is_empty())
            .map(|s| (s.content.as_ref(), line.style.patch(s.style)));
        let last = line
            .spans
            .iter()
            .rev()
            .find(|s| !s.content.is_empty())
            .map(|s| (s.content.as_ref(), line.style.patch(s.style)));
        let Some((f, l)) = first.zip(last) else {
            return false;
        };
        if !is_table_border_line(f, l, border_style) {
            return false;
        }
        if line.width() > budget {
            return true;
        }
        if f.0.starts_with('┌') {
            let junctions: usize = line
                .spans
                .iter()
                .map(|s| s.content.chars().filter(|&c| c == '┬').count())
                .sum();
            return junctions
                .saturating_add(1)
                .saturating_mul(MIN_READABLE_TABLE_COL_WIDTH)
                > budget;
        }
        false
    })
}

pub(super) fn classify_line_kind(
    line_is_code_block: bool,
    raw: &[RawSpan],
    table_border_style: Style,
) -> MarkdownLineKind {
    if line_is_code_block {
        return MarkdownLineKind::CodeBlock;
    }
    let first = raw
        .iter()
        .find(|s| !s.text.is_empty())
        .map(|s| (s.text.as_str(), s.style));
    let last = raw
        .iter()
        .rev()
        .find(|s| !s.text.is_empty())
        .map(|s| (s.text.as_str(), s.style));
    if let (Some(first), Some(last)) = (first, last)
        && is_table_border_line(first, last, table_border_style)
    {
        return MarkdownLineKind::Table;
    }
    MarkdownLineKind::Prose
}

fn is_table_border_line(first: (&str, Style), last: (&str, Style), border_style: Style) -> bool {
    first.1 == border_style
        && last.1 == border_style
        && first
            .0
            .chars()
            .next()
            .is_some_and(|c| matches!(c, '┌' | '├' | '└' | '│'))
        && last
            .0
            .chars()
            .next_back()
            .is_some_and(|c| matches!(c, '┐' | '┤' | '┘' | '│'))
}
