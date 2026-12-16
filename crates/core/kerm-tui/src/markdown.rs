//! Shared theme-aware Markdown rendering and bare HTTP(S) URL autolinking.

use kerm_app::find_http_urls;
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
};
use tui_markdown::{AlertKind, Options, StyleSheet};

use crate::Theme;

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
    let styles = KermMarkdownStyle { theme: *theme };
    let parsed = tui_markdown::from_str_with_options(input, &Options::new(styles));
    let code_style = styles.code();
    let link_style = styles.link();

    let lines = parsed
        .lines
        .into_iter()
        .map(|line| autolink_line(line, code_style, link_style))
        .collect::<Vec<_>>();
    Text::from(lines)
}

fn autolink_line(line: Line<'_>, code_style: Style, link_style: Style) -> Line<'static> {
    let line_is_code_block = line.style == code_style;
    let mut out_spans = Vec::with_capacity(line.spans.len());

    for span in line.spans {
        let effective_style = line.style.patch(span.style);
        let skip = line_is_code_block
            || span.style == code_style
            || effective_style.add_modifier.contains(Modifier::UNDERLINED);
        if skip {
            out_spans.push(Span::styled(span.content.into_owned(), effective_style));
        } else {
            push_autolinked_span(
                &mut out_spans,
                span.content.as_ref(),
                effective_style,
                link_style,
            );
        }
    }
    Line::from(out_spans)
}

fn push_autolinked_span(
    out: &mut Vec<Span<'static>>,
    text: &str,
    base_style: Style,
    link_style: Style,
) {
    let urls = find_http_urls(text);
    if urls.is_empty() {
        out.push(Span::styled(text.to_owned(), base_style));
        return;
    }
    let patched_link = base_style.patch(link_style);
    let mut cursor = 0_usize;
    for (range, slice) in urls {
        if cursor < range.start {
            out.push(Span::styled(
                text[cursor..range.start].to_owned(),
                base_style,
            ));
        }
        out.push(Span::styled(slice.to_owned(), patched_link));
        cursor = range.end;
    }
    if cursor < text.len() {
        out.push(Span::styled(text[cursor..].to_owned(), base_style));
    }
}

#[cfg(test)]
mod tests {
    use ratatui::style::{Color, Modifier};

    use super::render_markdown;
    use crate::{Theme, ThemePreset};

    #[test]
    fn renders_all_markdown_constructs_with_theme_tokens_and_zero_hardcoded_bg() {
        let theme = Theme::from_preset(ThemePreset::Light);
        let md = "\
# H1
## H2
### H3
#### H4

`inline_code` and https://example.com/bare

```rs
let url = \"https://inside-code.example\";
```

> Quoted text

| Col | Val |
| --- | --- |
| a | b |

1. First item
";
        let rendered = render_markdown(md, &theme);
        for line in &rendered.lines {
            assert!(
                line.style.bg.is_none(),
                "unexpected line bg: {:?}",
                line.style
            );
            for span in &line.spans {
                assert!(
                    span.style.bg.is_none(),
                    "unexpected span bg: {:?}",
                    span.style
                );
            }
        }
        let bare_url_span = rendered
            .lines
            .iter()
            .flat_map(|l| l.spans.iter())
            .find(|s| s.content.as_ref() == "https://example.com/bare");
        assert!(bare_url_span.is_some());
        if let Some(span) = bare_url_span {
            assert_eq!(span.style.fg, Some(theme.accent_secondary));
            assert!(span.style.add_modifier.contains(Modifier::UNDERLINED));
        }
        let code_url_underlined = rendered.lines.iter().flat_map(|l| l.spans.iter()).any(|s| {
            s.content.contains("https://inside-code.example")
                && s.style.add_modifier.contains(Modifier::UNDERLINED)
        });
        assert!(
            !code_url_underlined,
            "URL inside code block must not be autolinked"
        );
    }

    #[test]
    fn code_block_line_starting_with_gt_is_not_autolinked() {
        let theme = Theme::from_preset(ThemePreset::Charm);
        let rendered = render_markdown("```\n> curl https://example.com\n```", &theme);
        let underlined = rendered.lines.iter().flat_map(|l| l.spans.iter()).any(|s| {
            s.content.contains("https://example.com")
                && s.style.add_modifier.contains(Modifier::UNDERLINED)
        });
        assert!(
            !underlined,
            "code block line starting with `>` must not be autolinked"
        );
    }

    #[test]
    fn monochrome_mode_emits_zero_fg_or_bg_colors() {
        let mono = Theme::monochrome();
        let md =
            "# H1\n## H2\n`code` https://example.com\n> quote\n> [!WARNING]\n> watch out\n1. item";
        let rendered = render_markdown(md, &mono);
        for line in &rendered.lines {
            assert!(
                line.style.fg.is_none() || line.style.fg == Some(Color::Reset),
                "unexpected mono line fg: {:?}",
                line.style
            );
            assert!(
                line.style.bg.is_none() || line.style.bg == Some(Color::Reset),
                "unexpected mono line bg: {:?}",
                line.style
            );
            for span in &line.spans {
                assert!(
                    span.style.fg.is_none() || span.style.fg == Some(Color::Reset),
                    "unexpected mono span fg: {:?}",
                    span.style
                );
                assert!(
                    span.style.bg.is_none() || span.style.bg == Some(Color::Reset),
                    "unexpected mono span bg: {:?}",
                    span.style
                );
            }
        }
    }
}
