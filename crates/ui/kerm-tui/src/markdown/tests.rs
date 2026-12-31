use std::collections::HashSet;

use ratatui::style::{Color, Modifier, Style};

use super::{
    MarkdownLineKind, MarkdownOptions, highlight::has_builtin_syntax, highlight_code_lines,
    render_markdown, render_markdown_with_links, render_markdown_with_options,
};
use crate::{Theme, ThemePalette, ThemePreset};

#[test]
fn renders_all_markdown_constructs_with_theme_tokens_and_zero_hardcoded_bg() {
    let theme = Theme::from_preset(ThemePreset::KermLight);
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
    let theme = Theme::from_preset(ThemePreset::Kerm);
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
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let url = "https://en.wikipedia.org/wiki/Rust_(programming_language)";
    let rows = render_markdown_with_links(
        &format!("Read {url} today"),
        &theme,
        MarkdownOptions {
            compact_links: true,
            ..MarkdownOptions::default()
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
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let rows = render_markdown_with_links(
        "[Ratatui](https://ratatui.rs/)",
        &theme,
        MarkdownOptions {
            compact_links: true,
            ..MarkdownOptions::default()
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
    let theme = Theme::from_preset(ThemePreset::Kerm);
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
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let rows = render_markdown_with_links(
        "<https://ratatui.rs/>",
        &theme,
        MarkdownOptions {
            compact_links: true,
            ..MarkdownOptions::default()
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
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let rows = render_markdown_with_links(
        "[**Bold**](https://example.com) rocks",
        &theme,
        MarkdownOptions {
            compact_links: true,
            ..MarkdownOptions::default()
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
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let rows = render_markdown_with_links(
        "[`code`](https://example.com)",
        &theme,
        MarkdownOptions {
            compact_links: true,
            ..MarkdownOptions::default()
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
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let md = "\
| Service | Description |
| --- | --- |
| kChat | Real-time team messaging with channels, threads, and Markdown tables |
";
    let rendered = render_markdown_with_options(
        md,
        &theme,
        MarkdownOptions {
            table_width: Some(40),
            ..MarkdownOptions::default()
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
    for theme in [Theme::from_preset(ThemePreset::Kerm), Theme::monochrome()] {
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
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let three_col = "\
| Service | Status | Description |
| --- | --- | --- |
| kChat | Active | Real-time team messaging with channels and threads |
";
    let wrapped = render_markdown_with_options(
        three_col,
        &theme,
        MarkdownOptions {
            table_width: Some(50),
            ..MarkdownOptions::default()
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
            table_width: Some(70),
            ..MarkdownOptions::default()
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
    let theme = Theme::from_preset(ThemePreset::Kerm);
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
            ..MarkdownOptions::default()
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

fn collect_code_body_rgb_fgs(rows: &[super::MarkdownLine]) -> HashSet<(u8, u8, u8)> {
    let code_rows: Vec<_> = rows
        .iter()
        .filter(|r| r.kind == MarkdownLineKind::CodeBlock)
        .collect();
    assert!(
        code_rows.len() >= 2,
        "expected language header + body lines, got: {code_rows:?}"
    );
    let mut colors = HashSet::new();
    for row in &code_rows[1..] {
        for ls in &row.spans {
            assert!(
                ls.span.style.bg.is_none(),
                "highlighted code span must never emit bg: {:?}",
                ls.span
            );
            assert!(
                ls.link_url.is_none(),
                "highlighted code span must never carry link_url: {ls:?}"
            );
            if let Some(Color::Rgb(r, g, b)) = ls.span.style.fg {
                colors.insert((r, g, b));
            }
        }
    }
    colors
}

#[test]
fn recognized_languages_and_aliases_emit_rgb_fg_without_bg_on_dark_and_light_themes() {
    let samples = [
        (
            "rust",
            "pub fn greet(name: &str) -> usize { name.len() + 1 }",
        ),
        ("json", r#"{"enabled": true, "count": 42, "name": "kerm"}"#),
        (
            "python",
            "def greet(name: str) -> int:\n    return len(name) + 1",
        ),
        ("bash", "export KERM_ENV=\"prod\"\necho \"hello $KERM_ENV\""),
        ("yaml", "service: kerm\nretries: 3\nenabled: true"),
        ("js", "const total = items.filter(x => x > 0).length;"),
        ("ts", "export const answer: number = 42;"),
        ("toml", "[ui]\ntheme = \"kerm\"\nmouse = true"),
    ];
    for theme in [
        Theme::from_preset(ThemePreset::Kerm),
        Theme::from_preset(ThemePreset::KermLight),
    ] {
        let expected_header_style = Style::new()
            .fg(theme.text_muted)
            .add_modifier(Modifier::DIM);
        for (lang, body) in samples {
            let md = format!("```{lang}\n{body}\n```");
            let rows = render_markdown_with_links(&md, &theme, MarkdownOptions::default());
            assert!(
                rows.iter().all(|r| r.kind == MarkdownLineKind::CodeBlock),
                "every line of {lang} code block must be CodeBlock: {rows:?}"
            );
            assert!(
                rows.iter()
                    .flat_map(|r| r.spans.iter())
                    .all(|ls| !ls.span.content.contains("```")),
                "raw ``` fences must be hidden for {lang}: {rows:?}"
            );
            let fgs = collect_code_body_rgb_fgs(&rows);
            assert!(
                fgs.len() >= 2,
                "expected multiple distinct RGB fg colors for {lang} (is_light={}), got {fgs:?}",
                theme.is_light
            );
            // Opening fence is replaced by a subtle muted language header `─ {lang}`.
            let header = &rows[0].spans[0].span;
            assert_eq!(header.content.as_ref(), format!("─ {lang}"));
            assert_eq!(header.style, expected_header_style);
            assert!(header.style.bg.is_none());
        }
    }
}

#[test]
fn syntect_builtin_syntax_coverage_matches_alias_table() {
    // Built-in syntaxes present in syntect 5's default pack.
    for builtin in [
        "rs", "rust", "json", "py", "python", "sh", "bash", "zsh", "fish", "yaml", "js", "md",
        "sql", "go",
    ] {
        assert!(
            has_builtin_syntax(builtin),
            "expected {builtin} in syntect default syntax set"
        );
    }
    // Common tokens absent from syntect 5's default pack that rely on fallback_syntax_alias.
    for missing in [
        "ts",
        "tsx",
        "typescript",
        "jsx",
        "toml",
        "ini",
        "jsonc",
        "shell",
    ] {
        assert!(
            !has_builtin_syntax(missing),
            "expected {missing} to be absent from syntect default syntax set"
        );
    }
}

#[test]
fn custom_light_palette_uses_light_syntax_theme_distinct_from_dark() {
    let dark = Theme::from_preset(ThemePreset::Kerm);
    assert!(!dark.is_light);
    assert!(Theme::from_preset(ThemePreset::KermLight).is_light);
    assert!(!Theme::monochrome().is_light);

    let mut custom_palette = ThemePalette::from_preset(ThemePreset::Kerm);
    custom_palette.is_light = true;
    let custom_light = Theme::from_palette(custom_palette);
    assert!(custom_light.is_light);

    let md = "```rust\npub fn add(a: i32, b: i32) -> i32 { a + b }\n```";
    let dark_fgs = collect_code_body_rgb_fgs(&render_markdown_with_links(
        md,
        &dark,
        MarkdownOptions::default(),
    ));
    let light_fgs = collect_code_body_rgb_fgs(&render_markdown_with_links(
        md,
        &custom_light,
        MarkdownOptions::default(),
    ));
    assert_ne!(
        dark_fgs, light_fgs,
        "custom is_light=true theme must use InspiredGitHub rather than base16-ocean.dark"
    );
}

#[test]
fn monochrome_mode_short_circuits_syntax_highlighting_on_fenced_code_blocks() {
    let mono = Theme::monochrome();
    let md = "```rust\npub fn main() { println!(\"https://example.com\"); }\n```";
    let rows = render_markdown_with_links(md, &mono, MarkdownOptions::default());
    assert_eq!(rows.len(), 2, "expected header + body, got: {rows:?}");
    assert!(rows.iter().all(|r| r.kind == MarkdownLineKind::CodeBlock));
    assert_eq!(rows[0].spans[0].span.content.as_ref(), "─ rust");
    assert_eq!(
        rows[0].spans[0].span.style,
        Style::new().add_modifier(Modifier::DIM)
    );
    for row in &rows {
        for ls in &row.spans {
            assert!(
                ls.span.style.fg.is_none() || ls.span.style.fg == Some(Color::Reset),
                "unexpected mono fg in fenced code block: {:?}",
                ls.span
            );
            assert!(
                ls.span.style.bg.is_none() || ls.span.style.bg == Some(Color::Reset),
                "unexpected mono bg in fenced code block: {:?}",
                ls.span
            );
            assert!(ls.link_url.is_none());
        }
    }
}

#[test]
fn unrecognized_untagged_and_indented_code_blocks_fall_back_to_code_style() {
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let expected_code = Style::new().fg(theme.accent_secondary);
    let expected_header = Style::new()
        .fg(theme.text_muted)
        .add_modifier(Modifier::DIM);

    // Unrecognized language shows muted `─ unknownlang` header and plain code body, no ``` lines.
    let unknown_rows = render_markdown_with_links(
        "```unknownlang\nlet x = 1;\n```",
        &theme,
        MarkdownOptions::default(),
    );
    assert_eq!(unknown_rows.len(), 2, "got: {unknown_rows:?}");
    assert!(
        unknown_rows
            .iter()
            .all(|r| r.kind == MarkdownLineKind::CodeBlock)
    );
    assert_eq!(
        unknown_rows[0].spans[0].span.content.as_ref(),
        "─ unknownlang"
    );
    assert_eq!(unknown_rows[0].spans[0].span.style, expected_header);
    assert_eq!(unknown_rows[1].spans[0].span.content.as_ref(), "let x = 1;");
    assert_eq!(unknown_rows[1].spans[0].span.style, expected_code);

    // Untagged fenced and indented code blocks omit both fence lines completely.
    for md in ["```\nlet x = 1;\n```", "    let x = 1;\n"] {
        let rows = render_markdown_with_links(md, &theme, MarkdownOptions::default());
        assert_eq!(
            rows.len(),
            1,
            "expected single code line for {md:?}: {rows:?}"
        );
        assert_eq!(rows[0].kind, MarkdownLineKind::CodeBlock);
        assert_eq!(rows[0].spans[0].span.content.as_ref(), "let x = 1;");
        assert_eq!(rows[0].spans[0].span.style, expected_code);
    }
}

#[test]
fn empty_fenced_code_blocks_do_not_panic_or_leave_stray_fences() {
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let untagged = render_markdown_with_links("```\n```", &theme, MarkdownOptions::default());
    assert!(
        untagged
            .iter()
            .flat_map(|r| r.spans.iter())
            .all(|ls| !ls.span.content.contains("```")),
        "untagged empty code block must not leave stray fences: {untagged:?}"
    );
    let tagged = render_markdown_with_links("```rust\n```", &theme, MarkdownOptions::default());
    assert_eq!(tagged.len(), 1, "expected only header line: {tagged:?}");
    assert_eq!(tagged[0].spans[0].span.content.as_ref(), "─ rust");
    assert!(
        tagged
            .iter()
            .flat_map(|r| r.spans.iter())
            .all(|ls| !ls.span.content.contains("```"))
    );
}

#[test]
fn fence_info_string_with_metadata_still_highlights_language() {
    let theme = Theme::from_preset(ThemePreset::Kerm);
    for (info, expected_label) in [
        ("rust,no_run", "─ rust"),
        ("rust title=\"main.rs\"", "─ rust"),
        ("  RUST,ignore  ", "─ RUST"),
    ] {
        let md = format!("```{info}\npub fn answer() -> u32 {{ 42 }}\n```");
        let rows = render_markdown_with_links(&md, &theme, MarkdownOptions::default());
        assert_eq!(rows[0].spans[0].span.content.as_ref(), expected_label);
        let fgs = collect_code_body_rgb_fgs(&rows);
        assert!(
            fgs.len() >= 2,
            "expected Rust highlighting for info string {info:?}, got {fgs:?}"
        );
    }
}

#[test]
fn urls_inside_highlighted_code_blocks_are_never_autolinked() {
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let md =
        "```rust\n// See https://ratatui.rs/ for docs\nlet url = \"https://example.com/api\";\n```";
    let rows = render_markdown_with_links(
        md,
        &theme,
        MarkdownOptions {
            compact_links: true,
            ..MarkdownOptions::default()
        },
    );
    assert!(rows.iter().all(|r| r.kind == MarkdownLineKind::CodeBlock));
    for row in &rows {
        for ls in &row.spans {
            assert!(
                ls.link_url.is_none(),
                "URL inside highlighted code block must not be autolinked: {ls:?}"
            );
        }
    }
}

#[test]
fn fenced_code_block_inside_blockquote_preserves_blockquote_prefix_style_and_highlights_body() {
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let expected_quote = Style::new()
        .fg(theme.text_muted)
        .add_modifier(Modifier::ITALIC);
    let md = "> ```rs\n> pub fn answer() -> u32 { 42 }\n> ```";
    let rows = render_markdown_with_links(md, &theme, MarkdownOptions::default());
    assert_eq!(
        rows.len(),
        2,
        "expected header + body without closing fence: {rows:?}"
    );
    assert!(rows.iter().all(|r| r.kind == MarkdownLineKind::CodeBlock));

    // Both header and body must keep `>` in styles.blockquote() (never cyan styles.code()).
    for row in &rows {
        let quote_span = &row.spans[0].span;
        assert_eq!(quote_span.content.as_ref(), ">");
        assert_eq!(
            quote_span.style, expected_quote,
            "blockquote `>` prefix in code block must use blockquote style, got: {quote_span:?}"
        );
    }
    assert_eq!(rows[0].spans[2].span.content.as_ref(), "─ rs");

    let fgs = collect_code_body_rgb_fgs(&rows);
    assert!(
        fgs.len() >= 2,
        "expected highlighted tokens inside blockquoted code block, got {fgs:?}"
    );

    // Untagged blockquoted code block also keeps `>` in blockquote style.
    let plain_rows =
        render_markdown_with_links("> ```\n> plain\n> ```", &theme, MarkdownOptions::default());
    assert_eq!(plain_rows.len(), 1);
    assert_eq!(plain_rows[0].spans[0].span.content.as_ref(), ">");
    assert_eq!(plain_rows[0].spans[0].span.style, expected_quote);
}

#[test]
fn wide_highlighted_code_block_preserves_code_block_kind_on_all_lines() {
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let wide_line = format!(
        "pub fn long_signature() -> &'static str {{ \"{}\" }}",
        "x".repeat(120)
    );
    let md = format!("```rust\n{wide_line}\n```");
    let rows = render_markdown_with_links(
        &md,
        &theme,
        MarkdownOptions {
            compact_links: true,
            table_width: Some(60),
            ..MarkdownOptions::default()
        },
    );
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r.kind == MarkdownLineKind::CodeBlock));
    assert!(crate::linked_spans_width(&rows[1].spans) > 120);
}

#[test]
fn headings_render_without_hash_markers_while_preserving_styles() {
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let md = "# Title One\n\n## Title Two\n\n### Title Three\n\n#### Title Four";
    let rendered = render_markdown(md, &theme);
    let non_empty: Vec<_> = rendered
        .lines
        .iter()
        .filter(|l| !l.spans.is_empty())
        .collect();
    assert_eq!(
        non_empty.len(),
        4,
        "expected 4 heading lines: {non_empty:?}"
    );

    let expected = [
        (
            "Title One",
            theme.accent,
            Modifier::BOLD | Modifier::UNDERLINED,
        ),
        ("Title Two", theme.accent, Modifier::BOLD),
        ("Title Three", theme.accent_secondary, Modifier::BOLD),
        ("Title Four", theme.accent_secondary, Modifier::ITALIC),
    ];
    for (line, (text, color, modifier)) in non_empty.iter().zip(expected) {
        let joined: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(joined, text, "heading must omit `#` marker: {line:?}");
        assert_eq!(line.spans[0].style.fg, Some(color));
        assert!(line.spans[0].style.add_modifier.contains(modifier));
    }
}

#[test]
fn chat_token_highlighting_disabled_by_default() {
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let rows = render_markdown_with_links(
        "Ping @alice and @all in \\~general about #rust",
        &theme,
        MarkdownOptions::default(),
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].spans.len(),
        1,
        "expected unsplit plain span: {:?}",
        rows[0]
    );
    assert_eq!(rows[0].spans[0].span.style, Style::default());
}

fn find_span_style(row: &super::MarkdownLine, needle: &str) -> Option<Style> {
    row.spans
        .iter()
        .find(|ls| ls.span.content.as_ref() == needle)
        .map(|ls| ls.span.style)
}

#[test]
fn chat_token_highlighting_styles_tokens_in_color_theme() {
    let color = Theme::from_preset(ThemePreset::Kerm);
    let opts = MarkdownOptions {
        highlight_chat_tokens: true,
        ..MarkdownOptions::default()
    };
    let rows = render_markdown_with_links(
        "Hi @all @channel @here @alice #rust \\~general!",
        &color,
        opts,
    );
    assert_eq!(rows.len(), 1);
    for broadcast in ["@all", "@channel", "@here"] {
        assert_eq!(
            find_span_style(&rows[0], broadcast),
            Some(
                Style::new()
                    .fg(color.badge_mention)
                    .add_modifier(Modifier::BOLD)
            ),
            "unexpected style for {broadcast}"
        );
    }
    assert_eq!(
        find_span_style(&rows[0], "@alice"),
        Some(Style::new().fg(color.accent).add_modifier(Modifier::BOLD))
    );
    assert_eq!(
        find_span_style(&rows[0], "#rust"),
        Some(Style::new().fg(color.accent_secondary))
    );
    assert_eq!(
        find_span_style(&rows[0], "~general"),
        Some(
            Style::new()
                .fg(color.accent_secondary)
                .add_modifier(Modifier::BOLD)
        )
    );
}

#[test]
fn chat_token_highlighting_styles_tokens_in_monochrome_mode() {
    let mono = Theme::monochrome();
    let opts = MarkdownOptions {
        highlight_chat_tokens: true,
        ..MarkdownOptions::default()
    };
    let rows = render_markdown_with_links(
        "Hi @all @channel @here @alice #rust \\~general!",
        &mono,
        opts,
    );
    assert_eq!(rows.len(), 1);
    for ls in &rows[0].spans {
        assert!(
            ls.span.style.fg.is_none() && ls.span.style.bg.is_none(),
            "monochrome chat token span must emit zero colors: {:?}",
            ls.span
        );
    }
    for broadcast in ["@all", "@channel", "@here"] {
        assert_eq!(
            find_span_style(&rows[0], broadcast),
            Some(Style::new().add_modifier(Modifier::BOLD | Modifier::UNDERLINED)),
            "unexpected mono style for {broadcast}"
        );
    }
    assert_eq!(
        find_span_style(&rows[0], "@alice"),
        Some(Style::new().add_modifier(Modifier::BOLD))
    );
    assert_eq!(
        find_span_style(&rows[0], "#rust"),
        Some(Style::new().add_modifier(Modifier::ITALIC))
    );
    assert_eq!(
        find_span_style(&rows[0], "~general"),
        Some(Style::new().add_modifier(Modifier::UNDERLINED))
    );
}

#[test]
fn chat_token_highlighting_skips_inline_code_links_and_urls() {
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let md = "Inline `@bob #nope ~nah` and [@link #tag](https://example.com/~u#h) and https://example.com/~user#sec";
    let rows = render_markdown_with_links(
        md,
        &theme,
        MarkdownOptions {
            compact_links: true,
            highlight_chat_tokens: true,
            table_width: None,
            code_line_numbers: false,
        },
    );
    assert_eq!(rows.len(), 1);
    let spans = &rows[0].spans;

    let inline_code = spans
        .iter()
        .find(|ls| ls.span.content.as_ref() == "@bob #nope ~nah");
    assert!(
        inline_code.is_some(),
        "expected intact inline code: {spans:?}"
    );
    if let Some(ls) = inline_code {
        assert!(!ls.span.style.add_modifier.contains(Modifier::BOLD));
    }

    let md_link = spans
        .iter()
        .find(|ls| ls.link_url.as_deref() == Some("https://example.com/~u#h"));
    assert!(
        md_link.is_some(),
        "expected intact markdown link: {spans:?}"
    );
    if let Some(ls) = md_link {
        assert_eq!(ls.span.content.as_ref(), "@link #tag");
    }

    let bare_url = spans
        .iter()
        .find(|ls| ls.link_url.as_deref() == Some("https://example.com/~user#sec"));
    assert!(bare_url.is_some(), "expected intact bare URL: {spans:?}");
    if let Some(ls) = bare_url {
        assert_eq!(ls.span.content.as_ref(), "https://example.com/~user#sec");
        assert!(ls.span.style.add_modifier.contains(Modifier::UNDERLINED));
    }
}

#[test]
fn chat_token_highlighting_handles_strikethrough_escaped_tilde_and_code_blocks() {
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let md =
        "Keep ~~strike~~ and highlight \\~general\n\n```rs\nlet msg = \"@carol #code ~chan\";\n```";
    let rows = render_markdown_with_links(
        md,
        &theme,
        MarkdownOptions {
            highlight_chat_tokens: true,
            ..MarkdownOptions::default()
        },
    );
    let prose_spans: Vec<_> = rows
        .iter()
        .filter(|r| r.kind == MarkdownLineKind::Prose)
        .flat_map(|r| r.spans.iter())
        .collect();

    let strike = prose_spans
        .iter()
        .find(|ls| ls.span.content.as_ref() == "strike");
    assert!(
        strike.is_some(),
        "expected strikethrough span: {prose_spans:?}"
    );
    if let Some(ls) = strike {
        assert!(ls.span.style.add_modifier.contains(Modifier::CROSSED_OUT));
        assert_ne!(ls.span.style.fg, Some(theme.accent_secondary));
    }

    let chan = prose_spans
        .iter()
        .find(|ls| ls.span.content.as_ref() == "~general");
    assert!(chan.is_some(), "expected ~general span: {prose_spans:?}");
    if let Some(ls) = chan {
        assert_eq!(ls.span.style.fg, Some(theme.accent_secondary));
        assert!(ls.span.style.add_modifier.contains(Modifier::BOLD));
    }

    let code_rows: Vec<_> = rows
        .iter()
        .filter(|r| r.kind == MarkdownLineKind::CodeBlock)
        .collect();
    assert!(
        code_rows.len() >= 2,
        "expected code header + body: {code_rows:?}"
    );
    for row in code_rows {
        for ls in &row.spans {
            assert_ne!(ls.span.style.fg, Some(theme.badge_mention));
            assert!(!ls.span.style.add_modifier.contains(Modifier::BOLD));
        }
    }
}

fn collect_highlighted_rgb_fgs(
    rows: &[Vec<ratatui::text::Span<'static>>],
) -> HashSet<(u8, u8, u8)> {
    let mut colors = HashSet::new();
    for row in rows {
        for span in row {
            assert!(
                span.style.bg.is_none(),
                "highlight_code_lines must never emit bg: {span:?}"
            );
            if let Some(Color::Rgb(r, g, b)) = span.style.fg {
                colors.insert((r, g, b));
            }
        }
    }
    colors
}

#[test]
fn highlight_code_lines_highlights_common_extensions_and_svg_without_bg() {
    let samples = [
        (
            "main.rs",
            "pub fn greet(name: &str) -> usize { name.len() + 1 }",
        ),
        ("app.ts", "export const answer: number = 42;"),
        (
            "Cargo.toml",
            "[package]\nname = \"kerm\"\nedition = \"2024\"",
        ),
        ("config.json", r#"{"enabled": true, "count": 42}"#),
        ("deploy.sh", "export KERM_ENV=\"prod\"\necho \"$KERM_ENV\""),
        (
            "icon.svg",
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><circle cx=\"5\" r=\"4\"/></svg>",
        ),
        ("Makefile", "all:\n\tcargo test --workspace"),
        ("Dockerfile", "FROM rust:1.85\nRUN echo \"ok\""),
    ];
    for theme in [
        Theme::from_preset(ThemePreset::Kerm),
        Theme::from_preset(ThemePreset::KermLight),
    ] {
        for (filename, code) in samples {
            let rows = highlight_code_lines(code, filename, &theme);
            assert_eq!(rows.len(), code.lines().count());
            let fgs = collect_highlighted_rgb_fgs(&rows);
            assert!(
                fgs.len() >= 2,
                "expected multiple RGB fg colors for {filename} (is_light={}), got {fgs:?}",
                theme.is_light
            );
        }
    }
}

#[test]
fn highlight_code_lines_distinguishes_dark_and_light_themes() {
    let code = "pub fn add(a: i32, b: i32) -> i32 { a + b }";
    let dark = collect_highlighted_rgb_fgs(&highlight_code_lines(
        code,
        "lib.rs",
        &Theme::from_preset(ThemePreset::Kerm),
    ));
    let light = collect_highlighted_rgb_fgs(&highlight_code_lines(
        code,
        "lib.rs",
        &Theme::from_preset(ThemePreset::KermLight),
    ));
    assert_ne!(
        dark, light,
        "dark and light themes must use distinct palettes"
    );
}

#[test]
fn highlight_code_lines_falls_back_to_plain_spans_on_unknown_monochrome_and_empty_lines() {
    let code = "fn main() {\n\n    println!(\"hi\");\n}";
    let dark = Theme::from_preset(ThemePreset::Kerm);
    let mono = Theme::monochrome();

    // Empty lines are preserved with highlighted code.
    let rs_rows = highlight_code_lines(code, "main.rs", &dark);
    assert_eq!(rs_rows.len(), 4);
    assert_eq!(rs_rows[1], vec![ratatui::text::Span::raw("")]);

    // Unknown extension and monochrome both emit plain unstyled Span::raw rows.
    for (filename, theme) in [("notes.unknownext", &dark), ("main.rs", &mono)] {
        let rows = highlight_code_lines(code, filename, theme);
        assert_eq!(rows.len(), 4);
        let expected: Vec<_> = code
            .lines()
            .map(|l| vec![ratatui::text::Span::raw(l.to_owned())])
            .collect();
        assert_eq!(rows, expected, "expected plain fallback for {filename}");
    }
}

#[test]
fn render_markdown_re_sanitizes_decoded_char_refs_and_preserves_benign_refs() {
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let md = "ok &#x202e;spoof &#27;[31mred &#x200b;&#xfeff;&lrm;&ZeroWidthSpace; \
              It&#39;s &#65; &#128640;\n\n```&#x202e;rs\nlet x = 1;\n```";
    let rendered = render_markdown(md, &theme);
    let joined: String = rendered
        .lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .map(|span| span.content.as_ref())
        .collect();

    assert!(!joined.contains('\u{202e}'), "BiDi leaked: {joined:?}");
    assert!(!joined.contains('\x1b'), "ESC leaked: {joined:?}");
    assert!(!joined.contains('\u{200b}'), "ZWSP leaked: {joined:?}");
    assert!(!joined.contains('\u{feff}'), "BOM leaked: {joined:?}");
    assert!(
        !joined.chars().any(char::is_control),
        "control char leaked: {joined:?}"
    );
    assert!(
        !joined.chars().any(kerm_app::text::is_bidi_override),
        "BiDi override leaked: {joined:?}"
    );
    assert!(joined.contains("ok spoof "), "got: {joined:?}");
    assert!(joined.contains("red"), "got: {joined:?}");
    assert!(joined.contains("It's A 🚀"), "got: {joined:?}");
    assert!(joined.contains("─ rs"), "got: {joined:?}");
}

#[test]
fn code_line_numbers_renders_muted_aligned_gutter_on_fenced_blocks_only() {
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let expected_gutter_style = Style::new()
        .fg(theme.text_muted)
        .add_modifier(Modifier::DIM);
    let opts = MarkdownOptions {
        code_line_numbers: true,
        ..MarkdownOptions::default()
    };

    // Tagged fenced code block: header has no line number; body lines get 1-based gutter.
    let tagged = render_markdown_with_links("```rust\nlet a = 1;\nlet b = 2;\n```", &theme, opts);
    assert_eq!(tagged.len(), 3);
    assert_eq!(tagged[0].spans[0].span.content.as_ref(), "─ rust");
    assert_eq!(tagged[1].spans[0].span.content.as_ref(), "1 │ ");
    assert_eq!(tagged[1].spans[0].span.style, expected_gutter_style);
    assert_eq!(tagged[2].spans[0].span.content.as_ref(), "2 │ ");
    assert_eq!(tagged[2].spans[0].span.style, expected_gutter_style);

    // Untagged fenced code block: body lines get 1-based gutter.
    let untagged = render_markdown_with_links("```\nalpha\nbeta\n```", &theme, opts);
    assert_eq!(untagged.len(), 2);
    assert_eq!(untagged[0].spans[0].span.content.as_ref(), "1 │ ");
    assert_eq!(untagged[0].spans[1].span.content.as_ref(), "alpha");
    assert_eq!(untagged[1].spans[0].span.content.as_ref(), "2 │ ");
    assert_eq!(untagged[1].spans[1].span.content.as_ref(), "beta");

    // Indented code block is unaffected even when code_line_numbers is true.
    let indented = render_markdown_with_links("    let x = 1;\n    let y = 2;\n", &theme, opts);
    assert_eq!(indented.len(), 2);
    assert_eq!(indented[0].spans[0].span.content.as_ref(), "let x = 1;");
    assert_eq!(indented[1].spans[0].span.content.as_ref(), "let y = 2;");

    // code_line_numbers: false omits gutters completely.
    let disabled = render_markdown_with_links(
        "```rust\nlet a = 1;\n```",
        &theme,
        MarkdownOptions {
            code_line_numbers: false,
            ..MarkdownOptions::default()
        },
    );
    assert_eq!(disabled.len(), 2);
    assert!(!disabled[1].spans[0].span.content.contains('│'));
}

#[test]
fn code_line_numbers_right_aligns_two_digit_blocks_and_preserves_blockquotes_and_no_color() {
    let theme = Theme::from_preset(ThemePreset::Kerm);
    let opts = MarkdownOptions {
        code_line_numbers: true,
        ..MarkdownOptions::default()
    };

    // 10-line block right-aligns 1..=9 with leading space to match "10 │ ".
    let body: String = (1..=10)
        .map(|i| format!("line_{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let ten_lines = render_markdown_with_links(&format!("```\n{body}\n```"), &theme, opts);
    assert_eq!(ten_lines.len(), 10);
    assert_eq!(ten_lines[0].spans[0].span.content.as_ref(), " 1 │ ");
    assert_eq!(ten_lines[8].spans[0].span.content.as_ref(), " 9 │ ");
    assert_eq!(ten_lines[9].spans[0].span.content.as_ref(), "10 │ ");

    // Blockquoted fenced code block keeps `>` prefix before line number gutter.
    let expected_quote = Style::new()
        .fg(theme.text_muted)
        .add_modifier(Modifier::ITALIC);
    let quoted = render_markdown_with_links("> ```rs\n> let x = 1;\n> ```", &theme, opts);
    assert_eq!(quoted.len(), 2);
    assert_eq!(quoted[0].spans[0].span.content.as_ref(), ">");
    assert_eq!(quoted[0].spans[2].span.content.as_ref(), "─ rs");
    assert_eq!(quoted[1].spans[0].span.content.as_ref(), ">");
    assert_eq!(quoted[1].spans[0].span.style, expected_quote);
    assert_eq!(quoted[1].spans[2].span.content.as_ref(), "1 │ ");

    // NO_COLOR / monochrome emits zero fg/bg colors on line number gutters.
    let mono = Theme::monochrome();
    let mono_rows = render_markdown_with_links("```rs\nlet x = 1;\n```", &mono, opts);
    assert_eq!(mono_rows.len(), 2);
    let gutter = &mono_rows[1].spans[0].span;
    assert_eq!(gutter.content.as_ref(), "1 │ ");
    assert_eq!(gutter.style, Style::new().add_modifier(Modifier::DIM));
    assert!(gutter.style.fg.is_none());
    assert!(gutter.style.bg.is_none());
}
