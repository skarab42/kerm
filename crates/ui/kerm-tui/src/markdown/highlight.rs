//! Pure-Rust syntax highlighting for Markdown fenced code blocks via `syntect` (`regex-fancy`).
//!
//! Emits foreground colors and font-style modifiers (`BOLD`, `ITALIC`, `UNDERLINED`) only—never
//! background colors—so output stays compatible with dark, light, and transparent terminals.

use std::{ffi::OsStr, path::Path, sync::LazyLock};

use ratatui::{
    style::{Color, Modifier, Style},
    text::Span,
};
use syntect::{
    easy::HighlightLines,
    highlighting::{FontStyle, Style as SyntectStyle, Theme as SyntectTheme, ThemeSet},
    parsing::{SyntaxReference, SyntaxSet},
};
use tracing::warn;

use super::LinkedSpan;
use crate::Theme;

const DARK_THEME_NAME: &str = "base16-ocean.dark";
const LIGHT_THEME_NAME: &str = "InspiredGitHub";

static SYNTAX_SET: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_newlines);
static THEME_SET: LazyLock<ThemeSet> = LazyLock::new(ThemeSet::load_defaults);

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

    /// Highlights a single line of code text into [`LinkedSpan`]s with `link_url: None`.
    pub(super) fn highlight_code_text(
        &mut self,
        code: &str,
        fallback_style: Style,
    ) -> Vec<LinkedSpan> {
        highlight_single_line(&mut self.inner, code, fallback_style)
            .into_iter()
            .map(|span| LinkedSpan {
                span,
                link_url: None,
            })
            .collect()
    }
}

/// Highlights source code lines for `filename` using `syntect`, emitting foreground colors and
/// font-style modifiers only (never background colors).
///
/// Resolves syntax purely in-memory from `filename`'s extension or basename. Falls back to plain
/// unstyled [`Span::raw`] rows when `theme.monochrome` is `true` or no grammar matches.
#[must_use]
pub fn highlight_code_lines(code: &str, filename: &str, theme: &Theme) -> Vec<Vec<Span<'static>>> {
    let highlighter = (!theme.monochrome)
        .then(|| resolve_syntax_for_filename(filename).zip(resolve_theme(theme.is_light)))
        .flatten()
        .map(|(syntax, syn_theme)| HighlightLines::new(syntax, syn_theme));

    let Some(mut highlighter) = highlighter else {
        return code
            .lines()
            .map(|line| vec![Span::raw(line.to_owned())])
            .collect();
    };

    code.lines()
        .map(|line| highlight_single_line(&mut highlighter, line, Style::default()))
        .collect()
}

fn highlight_single_line(
    highlighter: &mut HighlightLines<'static>,
    code: &str,
    fallback_style: Style,
) -> Vec<Span<'static>> {
    let mut with_newline = String::with_capacity(code.len().saturating_add(1));
    with_newline.push_str(code);
    with_newline.push('\n');

    let ranges = match highlighter.highlight_line(&with_newline, &SYNTAX_SET) {
        Ok(ranges) => ranges,
        Err(err) => {
            warn!(error = %err, "syntect failed to highlight code line");
            return vec![Span::styled(code.to_owned(), fallback_style)];
        }
    };

    let mut spans = Vec::with_capacity(ranges.len());
    for (style, text) in ranges {
        let trimmed = text.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            continue;
        }
        spans.push(Span::styled(
            trimmed.to_owned(),
            syntect_to_ratatui_style(style),
        ));
    }
    if spans.is_empty() {
        spans.push(Span::styled(String::new(), fallback_style));
    }
    spans
}

/// Extracts the primary language token from a fenced code block info string.
///
/// Splits on whitespace or commas so info strings such as `"rust,no_run"` or
/// `"ts title=\"main.ts\""` resolve to `"rust"` and `"ts"`.
pub(super) fn extract_lang_token(info: &str) -> Option<&str> {
    info.trim()
        .split(|c: char| c.is_whitespace() || c == ',')
        .next()
        .filter(|token| !token.is_empty())
}

fn resolve_syntax_for_filename(filename: &str) -> Option<&'static SyntaxReference> {
    let path = Path::new(filename);
    if let Some(ext) = path.extension().and_then(OsStr::to_str) {
        return SYNTAX_SET
            .find_syntax_by_extension(ext)
            .or_else(|| resolve_syntax(ext));
    }
    let name = path.file_name().and_then(OsStr::to_str)?;
    resolve_syntax(name)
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
        "svg" => Some("xml"),
        "shell" | "console" | "dockerfile" | "env" | ".env" => Some("sh"),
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
