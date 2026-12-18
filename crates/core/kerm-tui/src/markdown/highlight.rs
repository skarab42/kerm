//! Pure-Rust syntax highlighting for Markdown fenced code blocks via `syntect` (`regex-fancy`).
//!
//! Emits foreground colors and font-style modifiers (`BOLD`, `ITALIC`, `UNDERLINED`) only—never
//! background colors—so output stays compatible with dark, light, and transparent terminals.

use std::sync::LazyLock;

use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use syntect::{
    easy::HighlightLines,
    highlighting::{FontStyle, Style as SyntectStyle, Theme as SyntectTheme, ThemeSet},
    parsing::{SyntaxReference, SyntaxSet},
};
use tracing::warn;

use super::{LinkedSpan, MarkdownLine, MarkdownLineKind, linked_span};

const DARK_THEME_NAME: &str = "base16-ocean.dark";
const LIGHT_THEME_NAME: &str = "InspiredGitHub";

static SYNTAX_SET: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_newlines);
static THEME_SET: LazyLock<ThemeSet> = LazyLock::new(ThemeSet::load_defaults);

/// Styles and flags governing fenced code block rendering.
#[derive(Clone, Copy)]
pub(super) struct CodeBlockStyles {
    pub(super) code: Style,
    pub(super) header: Style,
    pub(super) blockquote: Style,
    pub(super) monochrome: bool,
    pub(super) is_light: bool,
}

/// Tracks whether the line processor is currently inside a fenced code block and holds its
/// active syntax highlighter when the fence language is recognized.
pub(super) enum CodeBlockState {
    Outside,
    Inside(Option<Box<CodeBlockHighlighter>>),
}

impl CodeBlockState {
    /// Advances the code-block state machine for a line whose `line.style == styles.code`.
    ///
    /// Returns `None` when the line is an omitted fence delimiter (` ``` `).
    pub(super) fn step(
        &mut self,
        line: Line<'_>,
        next_is_code_block: bool,
        styles: CodeBlockStyles,
    ) -> Option<MarkdownLine> {
        match self {
            Self::Outside => self.open(line, next_is_code_block, styles),
            Self::Inside(_) if !next_is_code_block => {
                *self = Self::Outside;
                None
            }
            Self::Inside(Some(highlighter)) => {
                Some(highlighter.highlight_line(line, styles.code, styles.blockquote))
            }
            Self::Inside(None) => {
                Some(render_plain_code_line(line, styles.code, styles.blockquote))
            }
        }
    }

    fn open(
        &mut self,
        line: Line<'_>,
        next_is_code_block: bool,
        styles: CodeBlockStyles,
    ) -> Option<MarkdownLine> {
        let info = line
            .spans
            .last()
            .and_then(|span| span.content.strip_prefix("```"))
            .map(str::to_owned);
        let Some(info) = info else {
            return Some(render_plain_code_line(line, styles.code, styles.blockquote));
        };
        if next_is_code_block {
            let hl = if styles.monochrome {
                None
            } else {
                CodeBlockHighlighter::from_info_string(&info, styles.is_light).map(Box::new)
            };
            *self = Self::Inside(hl);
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

/// Stateful syntax highlighter for a single Markdown fenced code block.
pub(super) struct CodeBlockHighlighter {
    inner: HighlightLines<'static>,
}

impl CodeBlockHighlighter {
    /// Creates a highlighter for the fence `info` string and terminal brightness, or `None` when
    /// the language is empty or unrecognized.
    pub(super) fn from_info_string(info: &str, is_light: bool) -> Option<Self> {
        let token = extract_lang_token(info)?;
        let syntax = resolve_syntax(token)?;
        let theme = resolve_theme(is_light)?;
        Some(Self {
            inner: HighlightLines::new(syntax, theme),
        })
    }

    /// Highlights a code-block [`Line`], preserving any leading blockquote/list prefix spans
    /// (`line.spans[..len - 1]`) and emitting `MarkdownLineKind::CodeBlock` with `link_url: None`.
    pub(super) fn highlight_line(
        &mut self,
        line: Line<'_>,
        code_style: Style,
        blockquote_style: Style,
    ) -> MarkdownLine {
        build_code_line(line, blockquote_style, |code| {
            self.highlight_code_text(&code, code_style)
        })
    }

    fn highlight_code_text(&mut self, code: &str, fallback_style: Style) -> Vec<LinkedSpan> {
        let mut with_newline = String::with_capacity(code.len().saturating_add(1));
        with_newline.push_str(code);
        with_newline.push('\n');

        let ranges = match self.inner.highlight_line(&with_newline, &SYNTAX_SET) {
            Ok(ranges) => ranges,
            Err(err) => {
                warn!(error = %err, "syntect failed to highlight markdown code line");
                return vec![linked_span(code.to_owned(), fallback_style, None)];
            }
        };

        let mut spans = Vec::with_capacity(ranges.len());
        for (style, text) in ranges {
            let trimmed = text.trim_end_matches(['\r', '\n']);
            if trimmed.is_empty() {
                continue;
            }
            spans.push(linked_span(
                trimmed.to_owned(),
                syntect_to_ratatui_style(style),
                None,
            ));
        }
        if spans.is_empty() {
            spans.push(linked_span(String::new(), fallback_style, None));
        }
        spans
    }
}

/// Renders a subtle muted language header (`─ <token>`) for a tagged fenced code block,
/// preserving any leading blockquote/list prefix spans.
fn render_code_header_line(
    line: Line<'_>,
    token: &str,
    header_style: Style,
    blockquote_style: Style,
) -> MarkdownLine {
    build_code_line(line, blockquote_style, |_| {
        vec![linked_span(format!("─ {token}"), header_style, None)]
    })
}

/// Renders an unhighlighted code-block line with `code_style`, preserving blockquote `>` prefix
/// styling rather than coloring `>` with `code_style`.
fn render_plain_code_line(
    line: Line<'_>,
    code_style: Style,
    blockquote_style: Style,
) -> MarkdownLine {
    build_code_line(line, blockquote_style, |code| {
        vec![linked_span(code, code_style, None)]
    })
}

fn build_code_line(
    mut line: Line<'_>,
    blockquote_style: Style,
    build_body: impl FnOnce(String) -> Vec<LinkedSpan>,
) -> MarkdownLine {
    let code_text = line
        .spans
        .pop()
        .map_or_default(|span| span.content.into_owned());
    let mut spans = render_code_prefixes(line.spans, line.style, blockquote_style);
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
            linked_span(span.content.into_owned(), style, None)
        })
        .collect()
}

/// Extracts the primary language token from a fenced code block info string.
///
/// Splits on whitespace or commas so info strings such as `"rust,no_run"` or
/// `"ts title=\"main.ts\""` resolve to `"rust"` and `"ts"`.
fn extract_lang_token(info: &str) -> Option<&str> {
    info.trim()
        .split(|c: char| c.is_whitespace() || c == ',')
        .next()
        .filter(|token| !token.is_empty())
}

fn resolve_syntax(token: &str) -> Option<&'static SyntaxReference> {
    if let Some(syntax) = SYNTAX_SET.find_syntax_by_token(token) {
        return Some(syntax);
    }
    let alias = fallback_syntax_alias(token)?;
    SYNTAX_SET.find_syntax_by_token(alias)
}

/// Maps common language tags absent from `syntect`'s default syntax pack to the closest built-in
/// grammar.
fn fallback_syntax_alias(token: &str) -> Option<&'static str> {
    match token.to_ascii_lowercase().as_str() {
        "ts" | "tsx" | "typescript" | "jsx" | "mjs" | "cjs" => Some("js"),
        "toml" | "ini" | "cfg" | "conf" => Some("yaml"),
        "jsonc" | "json5" => Some("json"),
        "shell" | "console" => Some("sh"),
        _ => None,
    }
}

fn resolve_theme(is_light: bool) -> Option<&'static SyntectTheme> {
    let name = if is_light {
        LIGHT_THEME_NAME
    } else {
        DARK_THEME_NAME
    };
    let theme = THEME_SET.themes.get(name);
    if theme.is_none() {
        warn!(theme = name, "built-in syntect theme missing");
    }
    theme
}

const fn syntect_to_ratatui_style(style: SyntectStyle) -> Style {
    let fg = style.foreground;
    let mut out = Style::new().fg(Color::Rgb(fg.r, fg.g, fg.b));
    if style.font_style.contains(FontStyle::BOLD) {
        out = out.add_modifier(Modifier::BOLD);
    }
    if style.font_style.contains(FontStyle::ITALIC) {
        out = out.add_modifier(Modifier::ITALIC);
    }
    if style.font_style.contains(FontStyle::UNDERLINE) {
        out = out.add_modifier(Modifier::UNDERLINED);
    }
    out
}

#[cfg(test)]
pub(super) fn has_builtin_syntax(token: &str) -> bool {
    SYNTAX_SET.find_syntax_by_token(token).is_some()
}
