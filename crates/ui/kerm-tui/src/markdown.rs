//! Shared theme-aware Markdown rendering and bare HTTP(S) URL autolinking.

mod classify;
mod highlight;
mod style;
#[cfg(test)]
mod tests;

use kerm_app::{find_http_urls, is_http_url};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span, Text},
};
use tui_markdown::{Options, StyleSheet};

pub use self::highlight::highlight_code_lines;
use self::{
    classify::{classify_line_kind, should_unconstrain_tables},
    highlight::{CodeBlockState, CodeBlockStyles},
    style::{ChatTokenStyles, KermMarkdownStyle},
};
use crate::{Theme, text::sanitize_terminal_text};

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
    /// When `true`, highlights inline `@mention`, `#hashtag`, and `~channel` tokens in prose
    /// outside code blocks, inline code spans, Markdown links, and bare URLs.
    pub highlight_chat_tokens: bool,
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
            if should_unconstrain_tables(&constrained.lines, table_border_style, budget) {
                tui_markdown::from_str_with_options(input, &Options::new(styles))
            } else {
                constrained
            }
        },
    );
    let ctx = LineStyleContext {
        code_block: CodeBlockStyles {
            code: styles.code(),
            header: styles.code_header(),
            blockquote: styles.blockquote(),
            monochrome: theme.monochrome,
            is_light: theme.is_light,
        },
        link_style: styles.link(),
        table_border_style,
        compact_links: options.compact_links,
        chat_token_styles: options
            .highlight_chat_tokens
            .then(|| ChatTokenStyles::for_theme(*theme)),
    };

    process_lines(parsed.lines, ctx)
}

#[derive(Clone, Copy)]
struct LineStyleContext {
    code_block: CodeBlockStyles,
    link_style: Style,
    table_border_style: Style,
    compact_links: bool,
    chat_token_styles: Option<ChatTokenStyles>,
}

fn process_lines(lines: Vec<Line<'_>>, ctx: LineStyleContext) -> Vec<MarkdownLine> {
    let mut out = Vec::with_capacity(lines.len());
    let mut state = CodeBlockState::Outside;
    let mut iter = lines.into_iter().peekable();

    while let Some(line) = iter.next() {
        if line.style != ctx.code_block.code {
            state = CodeBlockState::Outside;
            out.push(process_line(line, ctx));
            continue;
        }
        let next_is_code_block = iter
            .peek()
            .is_some_and(|next| next.style == ctx.code_block.code);
        if let Some(rendered) = state.step(line, next_is_code_block, ctx.code_block) {
            out.push(rendered);
        }
    }
    out
}

pub(super) struct RawSpan {
    pub(super) text: String,
    pub(super) style: Style,
    pub(super) is_code: bool,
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

pub(super) fn linked_span(text: String, style: Style, link_url: Option<String>) -> LinkedSpan {
    LinkedSpan {
        span: Span::styled(text, style),
        link_url,
    }
}

fn process_line(line: Line<'_>, ctx: LineStyleContext) -> MarkdownLine {
    let line_is_code_block = line.style == ctx.code_block.code;
    let raw: Vec<RawSpan> = line
        .spans
        .into_iter()
        .map(|span| RawSpan {
            is_code: line_is_code_block || span.style == ctx.code_block.code,
            style: line.style.patch(span.style),
            text: sanitize_terminal_text(&span.content),
        })
        .collect();
    let kind = classify_line_kind(line_is_code_block, &raw, ctx.table_border_style);
    let compact = ctx.compact_links && kind != MarkdownLineKind::Table;

    let mut out = Vec::with_capacity(raw.len());
    let mut idx = 0_usize;
    while idx < raw.len() {
        if raw[idx].is_code {
            out.push(linked_span(raw[idx].text.clone(), raw[idx].style, None));
            idx += 1;
        } else if has_link_style(raw[idx].style, ctx.link_style) {
            idx = emit_link_run(&raw, idx, ctx.link_style, compact, &mut out);
        } else {
            idx = emit_plain_run(&raw, idx, ctx, &mut out);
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
    ctx: LineStyleContext,
    out: &mut Vec<LinkedSpan>,
) -> usize {
    let style = raw[start].style;
    let mut merged = raw[start].text.clone();
    let mut end = start + 1;
    while end < raw.len()
        && !raw[end].is_code
        && !has_link_style(raw[end].style, ctx.link_style)
        && raw[end].style == style
    {
        merged.push_str(&raw[end].text);
        end += 1;
    }
    if style.add_modifier.contains(Modifier::UNDERLINED) {
        out.push(linked_span(merged, style, None));
    } else {
        push_autolinked_span(out, &merged, style, ctx.link_style, ctx.chat_token_styles);
    }
    end
}

fn push_autolinked_span(
    out: &mut Vec<LinkedSpan>,
    text: &str,
    base_style: Style,
    link_style: Style,
    chat_token_styles: Option<ChatTokenStyles>,
) {
    let urls = find_http_urls(text);
    if urls.is_empty() {
        push_plain_segment(out, text, base_style, chat_token_styles);
        return;
    }
    let patched_link = base_style.patch(link_style);
    let mut cursor = 0_usize;
    for (range, slice) in urls {
        if cursor < range.start {
            push_plain_segment(
                out,
                &text[cursor..range.start],
                base_style,
                chat_token_styles,
            );
        }
        out.push(linked_span(
            slice.to_owned(),
            patched_link,
            Some(slice.to_owned()),
        ));
        cursor = range.end;
    }
    if cursor < text.len() {
        push_plain_segment(out, &text[cursor..], base_style, chat_token_styles);
    }
}

fn push_plain_segment(
    out: &mut Vec<LinkedSpan>,
    text: &str,
    base_style: Style,
    chat_token_styles: Option<ChatTokenStyles>,
) {
    if let Some(token_styles) = chat_token_styles {
        token_styles.push_segment(out, text, base_style);
    } else {
        out.push(linked_span(text.to_owned(), base_style, None));
    }
}
