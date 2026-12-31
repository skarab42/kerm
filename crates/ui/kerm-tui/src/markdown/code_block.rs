//! Fenced code block state machine, muted language headers, and optional 1-based line numbers.

use std::collections::VecDeque;

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};
use ratatui::{
    style::Style,
    text::{Line, Span},
};

use super::{
    LinkedSpan, MarkdownLine, MarkdownLineKind,
    highlight::{CodeBlockHighlighter, extract_lang_token},
    linked_span,
};
use crate::text::sanitize_terminal_text;

/// Collects a queue of `is_fenced` flags for every `CommonMark` code block in `input` in document
/// order, so `tui-markdown` code blocks can distinguish fenced blocks from indented blocks.
pub(super) fn collect_fenced_code_block_flags(input: &str) -> VecDeque<bool> {
    let options = Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM;
    Parser::new_ext(input, options)
        .filter_map(|event| match event {
            Event::Start(Tag::CodeBlock(kind)) => Some(matches!(kind, CodeBlockKind::Fenced(_))),
            _ => None,
        })
        .collect()
}

/// Styles and flags governing fenced code block rendering.
#[derive(Clone, Copy)]
pub(super) struct CodeBlockStyles {
    pub(super) code: Style,
    pub(super) header: Style,
    pub(super) blockquote: Style,
    pub(super) monochrome: bool,
    pub(super) is_light: bool,
    pub(super) line_numbers: bool,
}

/// Active state for an open fenced code block.
pub(super) struct ActiveCodeBlock {
    highlighter: Option<Box<CodeBlockHighlighter>>,
    line_num: usize,
    gutter_width: usize,
    show_line_numbers: bool,
}

/// Processes all parsed `tui-markdown` lines through the fenced code block state machine,
/// delegating non-code lines to `process_prose`.
pub(super) fn process_markdown_lines(
    lines: Vec<Line<'_>>,
    styles: CodeBlockStyles,
    mut fenced_flags: VecDeque<bool>,
    process_prose: impl Fn(Line<'_>) -> MarkdownLine,
) -> Vec<MarkdownLine> {
    let mut out = Vec::with_capacity(lines.len());
    let mut state = CodeBlockState::Outside;
    let is_code: Vec<bool> = lines.iter().map(|line| line.style == styles.code).collect();

    for (idx, line) in lines.into_iter().enumerate() {
        if !is_code[idx] {
            state = CodeBlockState::Outside;
            out.push(process_prose(line));
            continue;
        }
        let next_is_code_block = is_code.get(idx + 1).copied().unwrap_or(false);
        let body_lines = if matches!(state, CodeBlockState::Outside) {
            is_code[idx..]
                .iter()
                .take_while(|&&c| c)
                .count()
                .saturating_sub(2)
        } else {
            0
        };
        if let Some(rendered) = state.step(
            line,
            (next_is_code_block, body_lines),
            styles,
            &mut fenced_flags,
        ) {
            out.push(rendered);
        }
    }
    out
}

/// Tracks whether the line processor is currently inside a fenced code block and holds its
/// active syntax highlighter when the fence language is recognized.
enum CodeBlockState {
    Outside,
    Inside(ActiveCodeBlock),
}

impl CodeBlockState {
    /// Advances the code-block state machine for a line whose `line.style == styles.code`.
    ///
    /// Returns `None` when the line is an omitted fence delimiter (` ``` `).
    fn step(
        &mut self,
        line: Line<'_>,
        (next_is_code_block, body_lines): (bool, usize),
        styles: CodeBlockStyles,
        fenced_flags: &mut VecDeque<bool>,
    ) -> Option<MarkdownLine> {
        match self {
            Self::Outside => {
                self.open(line, (next_is_code_block, body_lines), styles, fenced_flags)
            }
            Self::Inside(_) if !next_is_code_block => {
                *self = Self::Outside;
                None
            }
            Self::Inside(block) => {
                let gutter = block.show_line_numbers.then(|| {
                    linked_span(
                        format!("{:>width$} │ ", block.line_num, width = block.gutter_width),
                        styles.header,
                        None,
                    )
                });
                block.line_num += 1;
                Some(match block.highlighter.as_deref_mut() {
                    Some(hl) => build_code_line(line, gutter, styles.blockquote, |code| {
                        hl.highlight_code_text(&code, styles.code)
                    }),
                    None => render_plain_code_line(line, gutter, styles.code, styles.blockquote),
                })
            }
        }
    }

    fn open(
        &mut self,
        line: Line<'_>,
        (next_is_code_block, body_lines): (bool, usize),
        styles: CodeBlockStyles,
        fenced_flags: &mut VecDeque<bool>,
    ) -> Option<MarkdownLine> {
        let info = line
            .spans
            .last()
            .and_then(|span| span.content.strip_prefix("```"))
            .map(sanitize_terminal_text);
        let Some(info) = info else {
            return Some(render_plain_code_line(
                line,
                None,
                styles.code,
                styles.blockquote,
            ));
        };
        let is_fenced = fenced_flags.pop_front().unwrap_or(false);
        if next_is_code_block {
            let highlighter = if styles.monochrome {
                None
            } else {
                CodeBlockHighlighter::from_info_string(&info, styles.is_light).map(Box::new)
            };
            *self = Self::Inside(ActiveCodeBlock {
                highlighter,
                line_num: 1,
                gutter_width: decimal_width(body_lines),
                show_line_numbers: styles.line_numbers && is_fenced,
            });
        }
        let token = extract_lang_token(&info)?;
        Some(render_code_header_line(
            line,
            token,
            styles.header,
            styles.blockquote,
        ))
    }
}

const fn decimal_width(mut n: usize) -> usize {
    let mut width = 1;
    while n >= 10 {
        n /= 10;
        width += 1;
    }
    width
}

/// Renders a subtle muted language header (`─ <token>`) for a tagged fenced code block,
/// preserving any leading blockquote/list prefix spans.
fn render_code_header_line(
    line: Line<'_>,
    token: &str,
    header_style: Style,
    blockquote_style: Style,
) -> MarkdownLine {
    build_code_line(line, None, blockquote_style, |_| {
        vec![linked_span(format!("─ {token}"), header_style, None)]
    })
}

/// Renders an unhighlighted code-block line with `code_style`, preserving blockquote `>` prefix
/// styling rather than coloring `>` with `code_style`.
fn render_plain_code_line(
    line: Line<'_>,
    gutter: Option<LinkedSpan>,
    code_style: Style,
    blockquote_style: Style,
) -> MarkdownLine {
    build_code_line(line, gutter, blockquote_style, |code| {
        vec![linked_span(code, code_style, None)]
    })
}

fn build_code_line(
    mut line: Line<'_>,
    gutter: Option<LinkedSpan>,
    blockquote_style: Style,
    build_body: impl FnOnce(String) -> Vec<LinkedSpan>,
) -> MarkdownLine {
    let code_text = line
        .spans
        .pop()
        .map_or_default(|span| sanitize_terminal_text(&span.content));
    let mut spans = render_code_prefixes(line.spans, line.style, blockquote_style);
    if let Some(gutter_span) = gutter {
        spans.push(gutter_span);
    }
    spans.extend(build_body(code_text));
    MarkdownLine {
        spans,
        kind: MarkdownLineKind::CodeBlock,
    }
}

fn render_code_prefixes(
    prefix_spans: Vec<Span<'_>>,
    line_style: Style,
    blockquote_style: Style,
) -> Vec<LinkedSpan> {
    prefix_spans
        .into_iter()
        .map(|span| {
            let style = if span.content.as_ref() == ">" && span.style.fg.is_none() {
                blockquote_style
            } else {
                line_style.patch(span.style)
            };
            linked_span(sanitize_terminal_text(&span.content), style, None)
        })
        .collect()
}
