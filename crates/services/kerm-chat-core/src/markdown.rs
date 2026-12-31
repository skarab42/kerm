//! Chat-specific Markdown pre-processing (shortcode resolution, character-reference
//! neutralization, extension escaping, hard breaks).

mod code_blocks;
mod entities;

use std::ops::Range;

use kerm_app::markdown_scan::{
    CodeBlockTracker, LineCodeKind, excluded_inline_ranges, is_escaped_at, parse_opening_fence,
    strip_up_to_three_spaces,
};
use pulldown_cmark::{Event, Options, Parser, TagEnd};

pub use self::code_blocks::{ExtractedCodeBlock, extract_fenced_code_blocks};
use self::entities::{is_plain_text_hazard, neutralize_hazardous_char_refs};

/// Prepares a raw chat message for Markdown rendering with `:shortcode:` emojis,
/// sanitization, extension escaping (`$`/`~`/`^`/`---`), and `CommonMark` hard line breaks.
///
/// Frontends requiring additional terminal cell-width sanitization (such as `kerm-chat` via
/// `kerm_tui::format_multiline_text`) should pre-format and call
/// [`prepare_formatted_chat_markdown`].
#[must_use]
pub fn prepare_chat_markdown(raw: &str) -> String {
    let formatted = kerm_app::format_multiline_text(raw);
    prepare_formatted_chat_markdown(&formatted)
}

/// Applies hazardous character-reference neutralization, chat Markdown extension escaping, and
/// hard-break preservation to already-sanitized, shortcode-expanded multiline text.
#[must_use]
pub fn prepare_formatted_chat_markdown(formatted: &str) -> String {
    let neutralized = neutralize_hazardous_char_refs(formatted);
    let escaped = escape_chat_markdown_extensions(&neutralized);
    preserve_chat_newlines(&escaped)
}

/// Escapes `pulldown-cmark` extensions that misfire on everyday chat messages (`$50 to $100`,
/// `~10ms to ~20ms`, `HEAD^1`, leading `---` YAML front-matter) outside code blocks, inline code
/// spans, and URLs.
#[must_use]
pub fn escape_chat_markdown_extensions(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut tracker = CodeBlockTracker::default();

    for (idx, line) in input.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        if idx == 0 && is_yaml_frontmatter_delimiter(line) {
            out.push(' ');
            out.push_str(line);
            tracker.step_line(line);
            continue;
        }
        if tracker.step_line(line) == LineCodeKind::Normal {
            escape_inline_markdown_line(line, &mut out);
        } else {
            out.push_str(line);
        }
    }
    out
}

fn is_yaml_frontmatter_delimiter(line: &str) -> bool {
    line.starts_with("---") && line[3..].trim().is_empty()
}

pub(super) fn transform_outside_ranges(
    line: &str,
    excluded: &[Range<usize>],
    out: &mut String,
    mut transform: impl FnMut(&str, usize, usize, &mut String),
) {
    let mut cursor = 0_usize;
    for range in excluded {
        if cursor < range.start {
            transform(line, cursor, range.start, out);
        }
        out.push_str(&line[range.clone()]);
        cursor = range.end;
    }
    if cursor < line.len() {
        transform(line, cursor, line.len(), out);
    }
}

fn escape_inline_markdown_line(line: &str, out: &mut String) {
    let excluded = excluded_inline_ranges(line);
    transform_outside_ranges(line, &excluded, out, escape_inline_slice);
}

fn escape_inline_slice(line: &str, start: usize, end: usize, out: &mut String) {
    let bytes = line.as_bytes();
    let mut idx = start;
    while idx < end {
        match bytes[idx] {
            b'$' | b'^' => {
                if !is_escaped_at(bytes, idx) {
                    out.push('\\');
                }
                out.push(char::from(bytes[idx]));
                idx += 1;
            }
            b'~' => {
                let run = bytes[idx..end].iter().take_while(|&&b| b == b'~').count();
                if run == 1 && !is_escaped_at(bytes, idx) {
                    out.push_str(r"\~");
                } else {
                    out.push_str(&line[idx..idx + run]);
                }
                idx += run;
            }
            _ => {
                let Some(ch) = line[idx..end].chars().next() else {
                    break;
                };
                out.push(ch);
                idx += ch.len_utf8();
            }
        }
    }
}

/// Converts single newlines (`\n`) outside fenced/indented code blocks into `CommonMark` hard
/// line breaks (`"  \n"`) so chat messages break on every newline like Mattermost / kChat.
#[must_use]
pub fn preserve_chat_newlines(sanitized: &str) -> String {
    let lines: Vec<&str> = sanitized.split('\n').collect();
    let mut out = String::with_capacity(sanitized.len() + lines.len() * 2);
    let mut tracker = CodeBlockTracker::default();
    let mut in_table = false;

    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        out.push_str(line);

        if tracker.step_line(line) != LineCodeKind::Normal {
            in_table = false;
            continue;
        }
        if is_table_delimiter_row(line) {
            in_table = true;
        } else if in_table && !line.contains('|') {
            in_table = false;
        }

        if let Some(next) = lines.get(idx + 1)
            && should_append_hard_break(line, next, in_table)
        {
            out.push_str("  ");
        }
    }

    out
}

fn is_atx_heading(line: &str) -> bool {
    let Some(rest) = strip_up_to_three_spaces(line) else {
        return false;
    };
    let hashes = rest.bytes().take_while(|&b| b == b'#').count();
    (1..=6).contains(&hashes) && matches!(rest.as_bytes().get(hashes), None | Some(b' ' | b'\t'))
}

fn is_thematic_break(line: &str) -> bool {
    let Some(rest) = strip_up_to_three_spaces(line) else {
        return false;
    };
    let mut marker = None;
    let mut count = 0_usize;
    for ch in rest.chars() {
        if matches!(ch, ' ' | '\t') {
            continue;
        }
        if !matches!(ch, '-' | '*' | '_') {
            return false;
        }
        if *marker.get_or_insert(ch) != ch {
            return false;
        }
        count += 1;
    }
    count >= 3
}

fn is_setext_heading_underline(line: &str) -> bool {
    let Some(rest) = strip_up_to_three_spaces(line) else {
        return false;
    };
    let Some(marker) = rest.bytes().next().filter(|&b| b == b'=' || b == b'-') else {
        return false;
    };
    let run = rest.bytes().take_while(|&b| b == marker).count();
    run >= 1 && rest[run..].trim().is_empty()
}

fn is_table_delimiter_row(line: &str) -> bool {
    if !line.contains('|') {
        return false;
    }
    let trimmed = line.trim();
    let inner = trimmed.strip_prefix('|').unwrap_or(trimmed);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    let mut saw_cell = false;
    for cell in inner.split('|') {
        let cell = cell.trim();
        let core = cell.strip_prefix(':').unwrap_or(cell);
        let core = core.strip_suffix(':').unwrap_or(core);
        if core.is_empty() || !core.bytes().all(|b| b == b'-') {
            return false;
        }
        saw_cell = true;
    }
    saw_cell
}

fn ends_with_unescaped_backslash(line: &str) -> bool {
    line.bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 1
}

fn should_append_hard_break(line: &str, next: &str, in_table: bool) -> bool {
    if in_table || next.trim().is_empty() || parse_opening_fence(next).is_some() {
        return false;
    }
    if line.ends_with("  ") || ends_with_unescaped_backslash(line) {
        return false;
    }
    if line.trim_start().starts_with('|')
        || (line.contains('|') && is_table_delimiter_row(next))
        || is_atx_heading(line)
        || is_thematic_break(line)
        || is_setext_heading_underline(next)
    {
        return false;
    }
    true
}

/// Strips Markdown syntax into clean single-line plain text for notifications and previews.
///
/// Preserves visible text, inline code, link labels, and image alt text while separating blocks,
/// lines, list items, and table cells with single spaces.
#[must_use]
pub fn strip_markdown_to_plain_text(input: &str) -> String {
    let options =
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
    let parser = Parser::new_ext(input, options);
    let mut out = String::with_capacity(input.len());

    for event in parser {
        match event {
            Event::Text(text) | Event::Code(text) | Event::InlineHtml(text) | Event::Html(text) => {
                push_collapsed_text(&mut out, &text);
            }
            Event::SoftBreak
            | Event::HardBreak
            | Event::Rule
            | Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::BlockQuote(_)
                | TagEnd::CodeBlock
                | TagEnd::Item
                | TagEnd::TableCell
                | TagEnd::TableRow
                | TagEnd::TableHead,
            ) => {
                push_space_separator(&mut out);
            }
            Event::TaskListMarker(checked) => {
                push_space_separator(&mut out);
                out.push_str(if checked { "[x] " } else { "[ ] " });
            }
            _ => {}
        }
    }

    while out.ends_with(' ') {
        out.pop();
    }
    out
}

fn push_collapsed_text(out: &mut String, text: &str) {
    for ch in text.chars() {
        if ch.is_whitespace() {
            push_space_separator(out);
        } else if !is_plain_text_hazard(ch) {
            out.push(ch);
        }
    }
}

fn push_space_separator(out: &mut String) {
    if !out.is_empty() && !out.ends_with(' ') {
        out.push(' ');
    }
}

#[cfg(test)]
mod tests {
    use super::{prepare_chat_markdown, preserve_chat_newlines, strip_markdown_to_plain_text};

    #[test]
    fn prepare_chat_markdown_preserves_single_spacing_and_zwj_vs16_emojis() {
        assert_eq!(
            prepare_chat_markdown("Coucou ! 👋 Comment :rocket: ❤️ 👨‍👩‍👧‍👦"),
            "Coucou ! 👋 Comment 🚀 ❤️ 👨‍👩‍👧‍👦"
        );
    }

    #[test]
    fn preserve_chat_newlines_marks_soft_breaks_and_skips_code_blocks_and_structural_lines() {
        assert_eq!(
            preserve_chat_newlines("SPAM\nSPAM\nSPAM"),
            "SPAM  \nSPAM  \nSPAM"
        );
        assert_eq!(preserve_chat_newlines("a\n\nb"), "a\n\nb");
        assert_eq!(preserve_chat_newlines("> a\n> b"), "> a  \n> b");
        assert_eq!(preserve_chat_newlines("a  \nb"), "a  \nb");
        assert_eq!(preserve_chat_newlines("a\\\nb"), "a\\\nb");
        assert_eq!(preserve_chat_newlines("a\\\\\nb"), "a\\\\  \nb");
        assert_eq!(preserve_chat_newlines("a\\\\\\\nb"), "a\\\\\\\nb");

        let backtick_fence = "before\n```rs\nlet x = 1;\nlet y = 2;\n```\nafter1\nafter2";
        assert_eq!(
            preserve_chat_newlines(backtick_fence),
            "before\n```rs\nlet x = 1;\nlet y = 2;\n```\nafter1  \nafter2"
        );
        let tilde_fence = "~~~\nline1\nline2\n~~~\nafter1\nafter2";
        assert_eq!(
            preserve_chat_newlines(tilde_fence),
            "~~~\nline1\nline2\n~~~\nafter1  \nafter2"
        );
        assert_eq!(
            preserve_chat_newlines("```code```\nnext"),
            "```code```  \nnext"
        );
        assert_eq!(
            preserve_chat_newlines("intro\n\n    let a = 1;\n    let b = 2;\n\nout1\nout2"),
            "intro\n\n    let a = 1;\n    let b = 2;\n\nout1  \nout2"
        );
        assert_eq!(
            preserve_chat_newlines("| a | b |\n| --- | --- |\n| 1 | 2 |"),
            "| a | b |\n| --- | --- |\n| 1 | 2 |"
        );
        assert_eq!(preserve_chat_newlines("# Title\nBody"), "# Title\nBody");
        assert_eq!(preserve_chat_newlines("---\nBody"), "---\nBody");
    }

    #[test]
    fn preserve_chat_newlines_skips_borderless_pipe_tables_and_setext_headings() {
        let borderless = "col1 | col2\n--- | ---\nval1 | val2";
        assert_eq!(preserve_chat_newlines(borderless), borderless);
        assert_eq!(preserve_chat_newlines("Title\n==="), "Title\n===");
        assert_eq!(preserve_chat_newlines("Subtitle\n---"), "Subtitle\n---");
    }

    #[test]
    fn prepare_chat_markdown_neutralizes_frontmatter_and_escapes_math_sub_sup() {
        let fm = prepare_chat_markdown("---\nkey: value\n---");
        assert!(
            fm.starts_with(" ---"),
            "expected leading space before ---: {fm:?}"
        );
        let escaped = prepare_chat_markdown(
            "Cost $50 to $100, ~10ms to ~20ms, HEAD^1 and HEAD^2, ~~old~~, `$HOME`, https://ex.com/$a~b^c",
        );
        assert!(escaped.contains(r"\$50 to \$100"), "got: {escaped}");
        assert!(escaped.contains(r"\~10ms to \~20ms"), "got: {escaped}");
        assert!(escaped.contains(r"HEAD\^1 and HEAD\^2"), "got: {escaped}");
        assert!(escaped.contains("~~old~~"), "got: {escaped}");
        assert!(escaped.contains("`$HOME`"), "got: {escaped}");
        assert!(escaped.contains("https://ex.com/$a~b^c"), "got: {escaped}");
        assert_eq!(prepare_chat_markdown(r"\$10 \~2 \^3"), r"\$10 \~2 \^3");
    }

    #[test]
    fn strip_markdown_to_plain_text_strips_formatting_and_normalizes_blocks() {
        assert_eq!(
            strip_markdown_to_plain_text("**bold** and _italic_ and ~~old~~ with `cargo test`"),
            "bold and italic and old with cargo test"
        );
        assert_eq!(
            strip_markdown_to_plain_text("See [the docs](https://example.com) and ![logo](a.png)"),
            "See the docs and logo"
        );
        assert_eq!(
            strip_markdown_to_plain_text("# Heading\n\n> quoted line\n\n- item 1\n- item 2"),
            "Heading quoted line item 1 item 2"
        );
        assert_eq!(
            strip_markdown_to_plain_text("```rs\nlet x = 1;\nlet y = 2;\n```"),
            "let x = 1; let y = 2;"
        );
        assert_eq!(
            strip_markdown_to_plain_text("Cost $50 to $100, ~10ms, HEAD^1, Option<T>"),
            "Cost $50 to $100, ~10ms, HEAD^1, Option<T>"
        );
        assert_eq!(
            strip_markdown_to_plain_text("- [x] shipped\n- [ ] next"),
            "[x] shipped [ ] next"
        );
        assert_eq!(strip_markdown_to_plain_text("---"), "");
    }

    fn assert_no_decoded_hazards(prepared: &str) {
        let decoded: String = pulldown_cmark::Parser::new(prepared)
            .filter_map(|ev| match ev {
                pulldown_cmark::Event::Text(t) | pulldown_cmark::Event::Code(t) => {
                    Some(t.into_string())
                }
                _ => None,
            })
            .collect();
        assert!(!decoded.contains('\u{202e}'));
        assert!(!decoded.contains('\x1b'));
        assert!(!decoded.chars().any(char::is_control));
        assert!(!decoded.chars().any(kerm_app::text::is_bidi_override));
    }

    #[test]
    fn prepare_chat_markdown_neutralizes_hazardous_numeric_and_named_char_refs() {
        let prepared = prepare_chat_markdown(
            "ok &#x202e;spoof &#27;[31mred &#X200B;zw &#xfeff;bom &#155;csi &#0;nul \
             &lrm;l &rlm;r &ZeroWidthSpace;z &zwnj;n &zwj;j &NoBreak;w &Tab;t &NewLine;nl",
        );
        assert_eq!(prepared, "ok spoof [31mred zw bom csi nul l r z n j w t nl");
        assert_no_decoded_hazards(&prepared);
    }

    #[test]
    fn prepare_chat_markdown_preserves_benign_refs_escaped_refs_and_code_blocks() {
        // Benign numeric and named entities remain intact and decode normally.
        let benign = prepare_chat_markdown("It&#39;s &#x27;ok&#x27; &#65; &#128640; &amp; &lt;");
        assert_eq!(benign, "It&#39;s &#x27;ok&#x27; &#65; &#128640; &amp; &lt;");
        let decoded: String = pulldown_cmark::Parser::new(&benign)
            .filter_map(|ev| match ev {
                pulldown_cmark::Event::Text(t) => Some(t.into_string()),
                _ => None,
            })
            .collect();
        assert_eq!(decoded, "It's 'ok' A 🚀 & <");

        // Backslash-escaped refs, inline code spans, and code block bodies stay verbatim;
        // opening fence info strings and link destinations are still neutralized.
        let mixed = prepare_chat_markdown(
            "\\&#x202e; `&#x202e; &#27;` [link](https://example.com/&#x202e;a)\n\n```&#x202e;rs\nlet s = \"&#27;&#x202e;\";\n```",
        );
        assert!(mixed.contains(r"\&#x202e;"), "got: {mixed:?}");
        assert!(mixed.contains("`&#x202e; &#27;`"), "got: {mixed:?}");
        assert!(
            mixed.contains("[link](https://example.com/a)"),
            "got: {mixed:?}"
        );
        assert!(mixed.contains("```rs\n"), "got: {mixed:?}");
        assert!(
            mixed.contains("let s = \"&#27;&#x202e;\";"),
            "got: {mixed:?}"
        );
    }

    #[test]
    fn strip_markdown_to_plain_text_strips_decoded_hazardous_entities() {
        let plain = strip_markdown_to_plain_text("ok &#x202e;spoof &#27;[31mred &ZeroWidthSpace;x");
        assert!(!plain.contains('\u{202e}'));
        assert!(!plain.contains('\x1b'));
        assert!(!plain.contains('\u{200b}'));
        assert!(!plain.chars().any(char::is_control));
        assert!(!plain.chars().any(kerm_app::text::is_bidi_override));
        assert_eq!(plain, "ok spoof [31mred x");
    }

    #[test]
    fn prepare_chat_markdown_blocks_nested_reassembled_char_refs() {
        let prepared = prepare_chat_markdown("&#x&#27;202e;spoof &#&#27;27;[31mred &&#27;lrm;x");
        assert_eq!(prepared, "spoof [31mred x");
        assert_no_decoded_hazards(&prepared);
    }

    #[test]
    fn prepare_chat_markdown_neutralizes_entities_after_escaped_backtick() {
        let prepared = prepare_chat_markdown(r"\` &#x202e;spoof &#27;[31mred `");
        assert_eq!(prepared, r"\` spoof [31mred `");
        assert_no_decoded_hazards(&prepared);
    }

    #[test]
    fn strip_markdown_to_plain_text_preserves_compound_zwj_emojis() {
        assert_eq!(strip_markdown_to_plain_text("👨‍👩‍👧‍👦 👩‍💻"), "👨‍👩‍👧‍👦 👩‍💻");
    }
}
