use ratatui::style::{Color, Modifier};

use super::{
    MarkdownLineKind, MarkdownOptions, render_markdown, render_markdown_with_links,
    render_markdown_with_options,
};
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
    let md = "# H1\n## H2\n`code` https://example.com\n> quote\n> [!WARNING]\n> watch out\n1. item";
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

#[test]
fn bare_url_with_underscores_and_balanced_parens_is_single_underlined_linked_span() {
    let theme = Theme::from_preset(ThemePreset::Charm);
    let url = "https://en.wikipedia.org/wiki/Rust_(programming_language)";
    let rows = render_markdown_with_links(
        &format!("Read {url} today"),
        &theme,
        MarkdownOptions {
            compact_links: true,
            table_width: None,
        },
    );
    assert_eq!(rows.len(), 1);
    let matched: Vec<_> = rows[0]
        .spans
        .iter()
        .filter(|ls| ls.link_url.as_deref() == Some(url))
        .collect();
    assert_eq!(matched.len(), 1, "expected single URL span: {:?}", rows[0]);
    assert_eq!(matched[0].span.content.as_ref(), url);
    assert!(
        matched[0]
            .span
            .style
            .add_modifier
            .contains(Modifier::UNDERLINED)
    );
    assert_eq!(matched[0].span.style.fg, Some(theme.accent_secondary));
}

#[test]
fn compact_markdown_link_drops_parenthesized_url_and_attaches_metadata() {
    let theme = Theme::from_preset(ThemePreset::Charm);
    let rows = render_markdown_with_links(
        "[Ratatui](https://ratatui.rs/)",
        &theme,
        MarkdownOptions {
            compact_links: true,
            table_width: None,
        },
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].spans.len(), 1, "unexpected spans: {:?}", rows[0]);
    assert_eq!(rows[0].spans[0].span.content.as_ref(), "Ratatui");
    assert_eq!(
        rows[0].spans[0].link_url.as_deref(),
        Some("https://ratatui.rs/")
    );
    assert!(
        rows[0].spans[0]
            .span
            .style
            .add_modifier
            .contains(Modifier::UNDERLINED)
    );
}

#[test]
fn non_compact_markdown_link_preserves_parenthesized_url_with_link_metadata() {
    let theme = Theme::from_preset(ThemePreset::Charm);
    let rows = render_markdown_with_links(
        "[Ratatui](https://ratatui.rs/)",
        &theme,
        MarkdownOptions::default(),
    );
    assert_eq!(rows.len(), 1);
    let full_text: String = rows[0]
        .spans
        .iter()
        .map(|ls| ls.span.content.as_ref())
        .collect();
    assert_eq!(full_text, "Ratatui (https://ratatui.rs/)");
    assert_eq!(
        rows[0].spans[0].link_url.as_deref(),
        Some("https://ratatui.rs/")
    );
    assert_eq!(rows[0].spans[1].link_url, None);
    assert_eq!(
        rows[0].spans[2].link_url.as_deref(),
        Some("https://ratatui.rs/")
    );
    assert_eq!(rows[0].spans[3].link_url, None);
}

#[test]
fn compact_autolink_does_not_duplicate_url() {
    let theme = Theme::from_preset(ThemePreset::Charm);
    let rows = render_markdown_with_links(
        "<https://ratatui.rs/>",
        &theme,
        MarkdownOptions {
            compact_links: true,
            table_width: None,
        },
    );
    assert_eq!(rows.len(), 1);
    let full_text: String = rows[0]
        .spans
        .iter()
        .map(|ls| ls.span.content.as_ref())
        .collect();
    assert_eq!(full_text, "https://ratatui.rs/");
    assert_eq!(rows[0].spans.len(), 1);
    assert_eq!(
        rows[0].spans[0].link_url.as_deref(),
        Some("https://ratatui.rs/")
    );
}

#[test]
fn compact_bold_link_preserves_bold_modifier_and_trailing_text() {
    let theme = Theme::from_preset(ThemePreset::Charm);
    let rows = render_markdown_with_links(
        "[**Bold**](https://example.com) rocks",
        &theme,
        MarkdownOptions {
            compact_links: true,
            table_width: None,
        },
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].spans.len(), 2, "unexpected spans: {:?}", rows[0]);
    assert_eq!(rows[0].spans[0].span.content.as_ref(), "Bold");
    assert_eq!(
        rows[0].spans[0].link_url.as_deref(),
        Some("https://example.com")
    );
    assert!(
        rows[0].spans[0]
            .span
            .style
            .add_modifier
            .contains(Modifier::BOLD)
    );
    assert!(
        rows[0].spans[0]
            .span
            .style
            .add_modifier
            .contains(Modifier::UNDERLINED)
    );
    assert_eq!(rows[0].spans[1].span.content.as_ref(), " rocks");
    assert_eq!(rows[0].spans[1].link_url, None);
}

#[test]
fn inline_code_markdown_link_preserves_link_url_on_http_span() {
    let theme = Theme::from_preset(ThemePreset::Charm);
    let rows = render_markdown_with_links(
        "[`code`](https://example.com)",
        &theme,
        MarkdownOptions {
            compact_links: true,
            table_width: None,
        },
    );
    assert_eq!(rows.len(), 1);
    let has_linked_url = rows[0]
        .spans
        .iter()
        .any(|ls| ls.link_url.as_deref() == Some("https://example.com"));
    assert!(
        has_linked_url,
        "expected link_url on [`code`](https://example.com), got: {:?}",
        rows[0]
    );
}

#[test]
fn table_width_wraps_fitting_gfm_table_cells_within_budget() {
    let theme = Theme::from_preset(ThemePreset::Charm);
    let md = "\
| Service | Description |
| --- | --- |
| kChat | Real-time team messaging with channels, threads, and Markdown tables |
";
    let rendered = render_markdown_with_options(
        md,
        &theme,
        MarkdownOptions {
            compact_links: false,
            table_width: Some(40),
        },
    );
    assert!(rendered.lines.len() > 5, "expected wrapped cell rows");
    for line in &rendered.lines {
        assert!(
            line.width() <= 40,
            "table line exceeded width 40 (got {}): {line:?}",
            line.width()
        );
    }
}

#[test]
fn classifies_prose_table_and_code_block_lines_accurately() {
    let md = "\
Hello prose

> Blockquote line

> [!WARNING]
> Alert body

| A | B |
| --- | --- |
| 1 | 2 |

```rs
let box_chars = \"│ fake table │\";
```
";
    for theme in [Theme::from_preset(ThemePreset::Charm), Theme::monochrome()] {
        let rows = render_markdown_with_links(md, &theme, MarkdownOptions::default());
        let table_rows: Vec<_> = rows
            .iter()
            .filter(|r| r.kind == MarkdownLineKind::Table)
            .collect();
        let code_rows: Vec<_> = rows
            .iter()
            .filter(|r| r.kind == MarkdownLineKind::CodeBlock)
            .collect();
        let prose_rows: Vec<_> = rows
            .iter()
            .filter(|r| r.kind == MarkdownLineKind::Prose)
            .collect();

        assert!(
            table_rows.len() >= 4,
            "expected table rows, got: {table_rows:?}"
        );
        assert!(
            code_rows.iter().any(|r| {
                let s: String = r.spans.iter().map(|ls| ls.span.content.as_ref()).collect();
                s.contains("fake table")
            }),
            "code block with box-drawing chars must be CodeBlock, not Table"
        );
        assert!(prose_rows.iter().any(|r| {
            let s: String = r.spans.iter().map(|ls| ls.span.content.as_ref()).collect();
            s.contains("Hello prose")
        }));
        assert!(prose_rows.iter().any(|r| {
            let s: String = r.spans.iter().map(|ls| ls.span.content.as_ref()).collect();
            s.contains("Blockquote line")
        }));
        assert!(prose_rows.iter().any(|r| {
            let s: String = r.spans.iter().map(|ls| ls.span.content.as_ref()).collect();
            s.contains("Alert body")
        }));
    }
}

#[test]
fn three_col_table_wraps_cleanly_while_six_col_table_unconstrains_to_natural_width() {
    let theme = Theme::from_preset(ThemePreset::Charm);
    let three_col = "\
| Service | Status | Description |
| --- | --- | --- |
| kChat | Active | Real-time team messaging with channels and threads |
";
    let wrapped = render_markdown_with_options(
        three_col,
        &theme,
        MarkdownOptions {
            compact_links: false,
            table_width: Some(50),
        },
    );
    assert!(wrapped.lines.iter().all(|l| l.width() <= 50));

    let six_col = "\
| Service | Region | Latency | Throughput | Owner | Notes |
| --- | --- | --- | --- | --- | --- |
| kchat-api | ch-gva-1 | 12ms | 4200 req/s | Platform | Primary production cluster |
";
    let wide = render_markdown_with_options(
        six_col,
        &theme,
        MarkdownOptions {
            compact_links: false,
            table_width: Some(70),
        },
    );
    let max_w = wide
        .lines
        .iter()
        .map(ratatui::text::Line::width)
        .max()
        .unwrap_or(0);
    assert!(
        max_w > 70,
        "6-column table should unconstrain to natural width (> 70), got max_w={max_w}"
    );
    let joined: String = wide
        .lines
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(joined.contains("Primary production cluster"));
}

#[test]
fn compact_links_preserves_table_border_alignment_and_link_metadata() {
    let theme = Theme::from_preset(ThemePreset::Charm);
    let md = "\
| Crate | Link |
| --- | --- |
| ui | [Ratatui](https://ratatui.rs/) |
";
    let rows = render_markdown_with_links(
        md,
        &theme,
        MarkdownOptions {
            compact_links: true,
            table_width: Some(80),
        },
    );
    let table_rows: Vec<_> = rows
        .iter()
        .filter(|r| r.kind == MarkdownLineKind::Table)
        .collect();
    assert!(table_rows.len() >= 4);
    let expected_w = crate::linked_spans_width(&table_rows[0].spans);
    for row in &table_rows {
        assert_eq!(
            crate::linked_spans_width(&row.spans),
            expected_w,
            "every table row must keep identical width so right │ borders align"
        );
    }
    assert!(
        table_rows
            .iter()
            .flat_map(|r| r.spans.iter())
            .any(|ls| { ls.link_url.as_deref() == Some("https://ratatui.rs/") })
    );
}
