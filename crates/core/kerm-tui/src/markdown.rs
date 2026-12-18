//! Shared theme-aware Markdown rendering and bare HTTP(S) URL autolinking.

mod style;
#[cfg(test)]
mod tests;

use kerm_app::{find_http_urls, is_http_url};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span, Text},
};
use tui_markdown::{Options, StyleSheet};

use self::style::KermMarkdownStyle;
use crate::Theme;

/// A styled terminal span with optional clickable HTTP(S) hyperlink metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedSpan {
    /// Styled Ratatui span to render.
    pub span: Span<'static>,
    /// Target HTTP(S) URL when this span belongs to a Markdown link or autolinked bare URL.
    pub link_url: Option<String>,
}

/// Configuration options for theme-aware Markdown rendering.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MarkdownOptions {
    /// When `true`, `[label](url)` links drop the trailing ` (url)` text so OSC 8-capable
    /// terminals display only the styled label while remaining clickable.
    pub compact_links: bool,
    /// Optional target column width for GFM tables (`tui_markdown::Options::table_width`).
    pub table_width: Option<u16>,
}

/// Structural classification of a rendered Markdown line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkdownLineKind {
    /// Regular wrappable content (paragraphs, headings, lists, blockquotes, alerts).
    Prose,
    /// A rendered GFM table row (border or cell row).
    Table,
    /// A line inside a fenced or indented code block.
    CodeBlock,
}

impl MarkdownLineKind {
    /// Returns `true` when this line belongs to a wide non-wrapping block (`Table` or `CodeBlock`).
    #[must_use]
    pub const fn is_non_wrapping(self) -> bool {
        matches!(self, Self::Table | Self::CodeBlock)
    }
}

/// A rendered Markdown line carrying its [`LinkedSpan`]s and structural [`MarkdownLineKind`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownLine {
    /// Styled spans with optional HTTP(S) hyperlink metadata.
    pub spans: Vec<LinkedSpan>,
    /// Structural line classification for wrap vs horizontal-scroll layout decisions.
    pub kind: MarkdownLineKind,
}

/// Renders Markdown using the active [`Theme`] stylesheet and autolinks bare `http(s)://` URLs
/// outside code blocks, inline code spans, and existing Markdown links.
#[must_use]
pub fn render_markdown(input: &str, theme: &Theme) -> Text<'static> {
    render_markdown_with_options(input, theme, MarkdownOptions::default())
}

/// Renders Markdown to Ratatui [`Text`] using [`MarkdownOptions`] (e.g. `table_width` for modals).
#[must_use]
pub fn render_markdown_with_options(
    input: &str,
    theme: &Theme,
    options: MarkdownOptions,
) -> Text<'static> {
    let lines = render_markdown_with_links(input, theme, options)
        .into_iter()
        .map(|row| Line::from(row.spans.into_iter().map(|ls| ls.span).collect::<Vec<_>>()))
        .collect::<Vec<_>>();
    Text::from(lines)
}

/// Renders Markdown into structured [`MarkdownLine`] rows preserving clickable HTTP(S) URLs
/// and distinguishing wrappable prose from GFM tables and fenced code blocks.
#[must_use]
pub fn render_markdown_with_links(
    input: &str,
    theme: &Theme,
    options: MarkdownOptions,
) -> Vec<MarkdownLine> {
    let styles = KermMarkdownStyle { theme: *theme };
    let table_border_style = styles.table_border();
    let parsed = options.table_width.map_or_else(
        || tui_markdown::from_str_with_options(input, &Options::new(styles)),
        |width| {
            let constrained = tui_markdown::from_str_with_options(
                input,
                &Options::new(styles).table_width(width),
            );
            let budget = usize::from(width);
            if has_overflowing_table_line(&constrained.lines, table_border_style, budget) {
                tui_markdown::from_str_with_options(input, &Options::new(styles))
            } else {
                constrained
            }
        },
    );
    let ctx = LineStyleContext {
        code_style: styles.code(),
        link_style: styles.link(),
        table_border_style,
        compact_links: options.compact_links,
    };

    parsed
        .lines
        .into_iter()
        .map(|line| process_line(line, ctx))
        .collect()
}

#[derive(Clone, Copy)]
struct LineStyleContext {
    code_style: Style,
    link_style: Style,
    table_border_style: Style,
    compact_links: bool,
}

struct RawSpan {
    text: String,
    style: Style,
    is_code: bool,
}

fn has_link_style(style: Style, link_style: Style) -> bool {
    style.add_modifier.contains(Modifier::UNDERLINED)
        && (link_style.fg.is_none() || style.fg == link_style.fg)
}

fn match_markdown_link_suffix(tail: &[RawSpan], link_style: Style) -> Option<String> {
    let [open, dest, close, ..] = tail else {
        return None;
    };
    let open_ok = open.text == " (" && !open.is_code && !has_link_style(open.style, link_style);
    let dest_ok =
        !dest.is_code && has_link_style(dest.style, link_style) && is_http_url(&dest.text);
    let close_ok = close.text == ")" && !close.is_code && !has_link_style(close.style, link_style);
    (open_ok && dest_ok && close_ok).then(|| dest.text.clone())
}

fn linked_span(text: String, style: Style, link_url: Option<String>) -> LinkedSpan {
    LinkedSpan {
        span: Span::styled(text, style),
        link_url,
    }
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

fn has_overflowing_table_line(lines: &[Line<'_>], border_style: Style, budget: usize) -> bool {
    lines.iter().any(|line| {
        if line.width() <= budget {
            return false;
        }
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
        matches!((first, last), (Some(f), Some(l)) if is_table_border_line(f, l, border_style))
    })
}

fn classify_line_kind(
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

fn process_line(line: Line<'_>, ctx: LineStyleContext) -> MarkdownLine {
    let line_is_code_block = line.style == ctx.code_style;
    let raw: Vec<RawSpan> = line
        .spans
        .into_iter()
        .map(|span| RawSpan {
            is_code: line_is_code_block || span.style == ctx.code_style,
            style: line.style.patch(span.style),
            text: span.content.into_owned(),
        })
        .collect();
    let kind = classify_line_kind(line_is_code_block, &raw, ctx.table_border_style);

    let mut out = Vec::with_capacity(raw.len());
    let mut idx = 0_usize;
    while idx < raw.len() {
        if raw[idx].is_code {
            out.push(linked_span(raw[idx].text.clone(), raw[idx].style, None));
            idx += 1;
        } else if has_link_style(raw[idx].style, ctx.link_style) {
            idx = emit_link_run(&raw, idx, ctx.link_style, ctx.compact_links, &mut out);
        } else {
            idx = emit_plain_run(&raw, idx, ctx.link_style, &mut out);
        }
    }
    MarkdownLine { spans: out, kind }
}

fn emit_link_run(
    raw: &[RawSpan],
    start: usize,
    link_style: Style,
    compact_links: bool,
    out: &mut Vec<LinkedSpan>,
) -> usize {
    let mut label_end = start + 1;
    while label_end < raw.len()
        && !raw[label_end].is_code
        && has_link_style(raw[label_end].style, link_style)
    {
        label_end += 1;
    }

    if let Some(dest_url) = match_markdown_link_suffix(&raw[label_end..], link_style) {
        for item in &raw[start..label_end] {
            out.push(linked_span(
                item.text.clone(),
                item.style,
                Some(dest_url.clone()),
            ));
        }
        if !compact_links {
            let (open, dest, close) = (&raw[label_end], &raw[label_end + 1], &raw[label_end + 2]);
            out.push(linked_span(open.text.clone(), open.style, None));
            out.push(linked_span(dest.text.clone(), dest.style, Some(dest_url)));
            out.push(linked_span(close.text.clone(), close.style, None));
        }
        return label_end + 3;
    }

    for item in &raw[start..label_end] {
        let url = is_http_url(&item.text).then(|| item.text.clone());
        out.push(linked_span(item.text.clone(), item.style, url));
    }
    label_end
}

fn emit_plain_run(
    raw: &[RawSpan],
    start: usize,
    link_style: Style,
    out: &mut Vec<LinkedSpan>,
) -> usize {
    let style = raw[start].style;
    let mut merged = raw[start].text.clone();
    let mut end = start + 1;
    while end < raw.len()
        && !raw[end].is_code
        && !has_link_style(raw[end].style, link_style)
        && raw[end].style == style
    {
        merged.push_str(&raw[end].text);
        end += 1;
    }
    if style.add_modifier.contains(Modifier::UNDERLINED) {
        out.push(linked_span(merged, style, None));
    } else {
        push_autolinked_span(out, &merged, style, link_style);
    }
    end
}

fn push_autolinked_span(
    out: &mut Vec<LinkedSpan>,
    text: &str,
    base_style: Style,
    link_style: Style,
) {
    let urls = find_http_urls(text);
    if urls.is_empty() {
        out.push(linked_span(text.to_owned(), base_style, None));
        return;
    }
    let patched_link = base_style.patch(link_style);
    let mut cursor = 0_usize;
    for (range, slice) in urls {
        if cursor < range.start {
            out.push(linked_span(
                text[cursor..range.start].to_owned(),
                base_style,
                None,
            ));
        }
        out.push(linked_span(
            slice.to_owned(),
            patched_link,
            Some(slice.to_owned()),
        ));
        cursor = range.end;
    }
    if cursor < text.len() {
        out.push(linked_span(text[cursor..].to_owned(), base_style, None));
    }
}
