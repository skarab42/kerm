//! Shared theme-aware Markdown rendering and bare HTTP(S) URL autolinking.

#[cfg(test)]
mod tests;

use kerm_app::{find_http_urls, is_http_url};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
};
use tui_markdown::{AlertKind, Options, StyleSheet};

use crate::Theme;

/// A styled terminal span with optional clickable HTTP(S) hyperlink metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedSpan {
    /// Styled Ratatui span to render.
    pub span: Span<'static>,
    /// Target HTTP(S) URL when this span belongs to a Markdown link or autolinked bare URL.
    pub link_url: Option<String>,
}

/// Full `tui-markdown` stylesheet mapped exclusively to [`Theme`] semantic tokens.
///
/// Never uses hardcoded ANSI colors or opaque dark/light backgrounds; in monochrome (`NO_COLOR`)
/// mode it emits zero foreground or background colors and relies solely on terminal modifiers.
#[derive(Clone, Copy, Debug)]
struct KermMarkdownStyle {
    theme: Theme,
}

impl KermMarkdownStyle {
    const fn fg(&self, color: Color) -> Style {
        if self.theme.monochrome {
            Style::new()
        } else {
            Style::new().fg(color)
        }
    }

    const fn fg_or_mod(&self, color: Color, mono_mod: Modifier) -> Style {
        if self.theme.monochrome {
            Style::new().add_modifier(mono_mod)
        } else {
            Style::new().fg(color)
        }
    }
}

impl StyleSheet for KermMarkdownStyle {
    fn heading(&self, level: u8) -> Style {
        match level {
            1 => self
                .fg(self.theme.accent)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            2 => self.fg(self.theme.accent).add_modifier(Modifier::BOLD),
            3 => self
                .fg(self.theme.accent_secondary)
                .add_modifier(Modifier::BOLD),
            _ => self
                .fg(self.theme.accent_secondary)
                .add_modifier(Modifier::ITALIC),
        }
    }

    fn code(&self) -> Style {
        self.fg_or_mod(self.theme.accent_secondary, Modifier::DIM)
    }

    fn link(&self) -> Style {
        self.fg(self.theme.accent_secondary)
            .add_modifier(Modifier::UNDERLINED)
    }

    fn blockquote(&self) -> Style {
        self.fg_or_mod(self.theme.text_muted, Modifier::DIM)
            .add_modifier(Modifier::ITALIC)
    }

    fn heading_meta(&self) -> Style {
        self.fg(self.theme.text_muted).add_modifier(Modifier::DIM)
    }

    fn metadata_block(&self) -> Style {
        self.fg_or_mod(self.theme.text_muted, Modifier::DIM)
    }

    fn html(&self) -> Style {
        self.fg(self.theme.text_muted).add_modifier(Modifier::DIM)
    }

    fn math_inline(&self) -> Style {
        Style::default()
    }

    fn math_display(&self) -> Style {
        Style::default()
    }

    fn footnote_ref(&self) -> Style {
        self.fg(self.theme.text_muted)
            .add_modifier(Modifier::DIM | Modifier::ITALIC)
    }

    fn footnote_def(&self) -> Style {
        self.fg(self.theme.text_muted).add_modifier(Modifier::DIM)
    }

    fn definition_term(&self) -> Style {
        Style::default().add_modifier(Modifier::BOLD)
    }

    fn definition_description(&self) -> Style {
        Style::default()
    }

    fn alert(&self, kind: AlertKind) -> Style {
        if self.theme.monochrome {
            return Style::default();
        }
        let color = match kind {
            AlertKind::Note => self.theme.accent_secondary,
            AlertKind::Tip => self.theme.status_online,
            AlertKind::Important => self.theme.accent,
            AlertKind::Warning => self.theme.status_away,
            AlertKind::Caution => self.theme.error,
        };
        Style::default().fg(color)
    }

    fn table_header(&self) -> Style {
        self.fg(self.theme.accent).add_modifier(Modifier::BOLD)
    }

    fn table_cell(&self) -> Style {
        Style::default()
    }

    fn table_border(&self) -> Style {
        self.fg_or_mod(self.theme.divider, Modifier::DIM)
    }

    fn list_marker(&self) -> Style {
        self.fg_or_mod(self.theme.accent_secondary, Modifier::BOLD)
    }

    fn image_alt(&self) -> Style {
        self.fg(self.theme.text_muted)
            .add_modifier(Modifier::DIM | Modifier::ITALIC)
    }
}

/// Renders Markdown using the active [`Theme`] stylesheet and autolinks bare `http(s)://` URLs
/// outside code blocks, inline code spans, and existing Markdown links.
#[must_use]
pub fn render_markdown(input: &str, theme: &Theme) -> Text<'static> {
    let lines = render_markdown_with_links(input, theme, false)
        .into_iter()
        .map(|row| Line::from(row.into_iter().map(|ls| ls.span).collect::<Vec<_>>()))
        .collect::<Vec<_>>();
    Text::from(lines)
}

/// Renders Markdown into structured [`LinkedSpan`] rows preserving clickable HTTP(S) URLs.
///
/// When `compact_links` is `true`, `[label](url)` links drop the trailing ` (url)` text so
/// OSC 8-capable terminals display only the styled label while remaining clickable.
#[must_use]
pub fn render_markdown_with_links(
    input: &str,
    theme: &Theme,
    compact_links: bool,
) -> Vec<Vec<LinkedSpan>> {
    let styles = KermMarkdownStyle { theme: *theme };
    let parsed = tui_markdown::from_str_with_options(input, &Options::new(styles));
    let code_style = styles.code();
    let link_style = styles.link();

    parsed
        .lines
        .into_iter()
        .map(|line| process_line(line, code_style, link_style, compact_links))
        .collect()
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

fn process_line(
    line: Line<'_>,
    code_style: Style,
    link_style: Style,
    compact_links: bool,
) -> Vec<LinkedSpan> {
    let line_is_code_block = line.style == code_style;
    let raw: Vec<RawSpan> = line
        .spans
        .into_iter()
        .map(|span| RawSpan {
            is_code: line_is_code_block || span.style == code_style,
            style: line.style.patch(span.style),
            text: span.content.into_owned(),
        })
        .collect();

    let mut out = Vec::with_capacity(raw.len());
    let mut idx = 0_usize;
    while idx < raw.len() {
        if raw[idx].is_code {
            out.push(linked_span(raw[idx].text.clone(), raw[idx].style, None));
            idx += 1;
        } else if has_link_style(raw[idx].style, link_style) {
            idx = emit_link_run(&raw, idx, link_style, compact_links, &mut out);
        } else {
            idx = emit_plain_run(&raw, idx, link_style, &mut out);
        }
    }
    out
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
