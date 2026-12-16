//! Chat-specific text formatting (Markdown newline preservation, timestamps & presence labels)
//! plus `kerm-tui` text helpers.

use kerm_chat_api::models::user::PresenceState;
use kerm_tui::markdown_scan::{
    CodeBlockTracker, LineCodeKind, excluded_inline_ranges, parse_opening_fence,
    strip_up_to_three_spaces,
};
pub(crate) use kerm_tui::{init_local_offset, sanitize_multiline_text, sanitize_terminal_text};
use rust_i18n::t;

/// Formats a Unix millisecond timestamp as `HH:MM` in the local offset (fallback UTC).
#[must_use]
pub(crate) fn format_hhmm(unix_ms: u64) -> String {
    i64::try_from(unix_ms).map_or_else(|_| "--:--".to_owned(), kerm_tui::format_hhmm)
}

/// Formats a Unix millisecond timestamp as `YYYY-MM-DD` in the local offset (fallback UTC).
#[must_use]
pub(crate) fn format_date(unix_ms: u64) -> String {
    i64::try_from(unix_ms).map_or_else(|_| "----/--/--".to_owned(), kerm_tui::format_date)
}

/// Prepares a raw chat message for Markdown rendering by resolving `:shortcode:` emojis,
/// sanitizing control/ANSI sequences (preserving `\n`), escaping non-chat Markdown extensions
/// (`$`, standalone `~`, `^`, leading `---` front-matter), and converting single newlines into
/// `CommonMark` hard line breaks.
#[must_use]
pub(crate) fn prepare_chat_markdown(raw: &str) -> String {
    let formatted = kerm_tui::format_multiline_text(raw);
    let escaped = escape_chat_markdown_extensions(&formatted);
    preserve_chat_newlines(&escaped)
}

/// Escapes `pulldown-cmark` extensions that misfire on everyday chat messages (`$50 to $100`,
/// `~10ms to ~20ms`, `HEAD^1`, leading `---` YAML front-matter) outside code blocks, inline code
/// spans, and URLs.
fn escape_chat_markdown_extensions(input: &str) -> String {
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

fn escape_inline_markdown_line(line: &str, out: &mut String) {
    let excluded = excluded_inline_ranges(line);
    let mut cursor = 0_usize;
    for range in excluded {
        if cursor < range.start {
            escape_inline_slice(line, cursor, range.start, out);
        }
        out.push_str(&line[range.clone()]);
        cursor = range.end;
    }
    if cursor < line.len() {
        escape_inline_slice(line, cursor, line.len(), out);
    }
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

fn is_escaped_at(bytes: &[u8], idx: usize) -> bool {
    bytes[..idx]
        .iter()
        .rev()
        .take_while(|&&b| b == b'\\')
        .count()
        % 2
        == 1
}

/// Converts single newlines (`\n`) outside fenced/indented code blocks into `CommonMark` hard
/// line breaks (`"  \n"`) so chat messages break on every newline like Mattermost / kChat.
#[must_use]
pub(crate) fn preserve_chat_newlines(sanitized: &str) -> String {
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

/// Returns the localized human-readable label for a [`PresenceState`].
#[must_use]
pub(crate) fn presence_label(status: &PresenceState) -> String {
    match status {
        PresenceState::Online => t!("status.presence_online").into_owned(),
        PresenceState::Away => t!("status.presence_away").into_owned(),
        PresenceState::Dnd => t!("status.presence_dnd").into_owned(),
        PresenceState::Offline => t!("status.presence_offline").into_owned(),
        PresenceState::Other(raw) => raw.clone(),
    }
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::user::PresenceState;

    use super::{
        format_date, format_hhmm, prepare_chat_markdown, presence_label, preserve_chat_newlines,
        sanitize_multiline_text, sanitize_terminal_text,
    };

    #[test]
    fn formats_timestamps_cleanly() {
        assert_eq!(format_hhmm(1_765_026_000_000).len(), 5);
        assert_eq!(format_date(1_765_026_000_000).len(), 10);
    }

    #[test]
    fn strips_ansi_osc_and_control_characters_from_remote_text() {
        let evil = "hi\x1b]52;c;ZGF0YQ==\x07\x1b[2J\x1b[?1049l\u{009b}31m\x08world\nnext";
        let single = sanitize_terminal_text(evil);
        assert_eq!(single, "hiworld next");
        assert!(!single.chars().any(char::is_control));

        let multi = sanitize_multiline_text(evil);
        assert_eq!(multi, "hiworld\nnext");
        assert!(!multi.contains('\x1b'));
        assert!(!multi.contains('\x07'));
    }

    #[test]
    fn normalizes_macos_nfd_accents_and_narrow_spaces() {
        let macos_name = "Capture d'e\u{0301}cran\u{202f}2026-11-07.png";
        assert_eq!(
            sanitize_terminal_text(macos_name),
            "Capture d'écran 2026-11-07.png"
        );
    }

    #[test]
    fn prepare_chat_markdown_preserves_single_spacing_and_zwj_vs16_emojis() {
        assert_eq!(
            prepare_chat_markdown("Coucou ! 👋 Comment :rocket: ❤️ 👨‍👩‍👧‍👦"),
            "Coucou ! 👋 Comment 🚀 ❤️ 👨‍👩‍👧‍👦"
        );
    }

    #[test]
    fn formats_presence_labels_and_preserves_unknown_variants() {
        for status in PresenceState::STANDARD {
            assert_ne!(presence_label(status), "");
        }
        assert_eq!(
            presence_label(&PresenceState::Other("custom".to_owned())),
            "custom"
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

        // Fenced code blocks (backticks & tildes) are never modified, while lines after resume.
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

        // Inline triple-backtick span is not a fenced code block.
        assert_eq!(
            preserve_chat_newlines("```code```\nnext"),
            "```code```  \nnext"
        );

        // Indented code block after blank line, tables, headings, and thematic breaks stay untouched.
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
        // Leading --- must not be parsed as YAML front-matter swallowing the body.
        let fm = prepare_chat_markdown("---\nkey: value\n---");
        assert!(
            fm.starts_with(" ---"),
            "expected leading space before ---: {fm:?}"
        );
        let theme = kerm_tui::Theme::from_preset(kerm_tui::ThemePreset::Charm);
        let rendered_fm: String = kerm_tui::render_markdown(&fm, &theme)
            .lines
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            rendered_fm.contains("key: value"),
            "leading --- must not swallow body as YAML front-matter:\n{rendered_fm}"
        );
        // Dollar, single tilde, and caret escaped outside code/URLs; strikethrough preserved.
        let escaped = prepare_chat_markdown(
            "Cost $50 to $100, ~10ms to ~20ms, HEAD^1 and HEAD^2, ~~old~~, `$HOME`, https://ex.com/$a~b^c",
        );
        assert!(escaped.contains(r"\$50 to \$100"), "got: {escaped}");
        assert!(escaped.contains(r"\~10ms to \~20ms"), "got: {escaped}");
        assert!(escaped.contains(r"HEAD\^1 and HEAD\^2"), "got: {escaped}");
        assert!(escaped.contains("~~old~~"), "got: {escaped}");
        assert!(escaped.contains("`$HOME`"), "got: {escaped}");
        assert!(escaped.contains("https://ex.com/$a~b^c"), "got: {escaped}");
        // No double-escaping of already escaped characters.
        assert_eq!(prepare_chat_markdown(r"\$10 \~2 \^3"), r"\$10 \~2 \^3");
    }

    #[test]
    fn prepare_chat_markdown_renders_inline_lists_blockquotes_and_fences_cleanly() {
        let theme = kerm_tui::Theme::from_preset(kerm_tui::ThemePreset::Charm);
        let inline_md = prepare_chat_markdown("**a**\n`b`");
        let rendered_inline = kerm_tui::render_markdown(&inline_md, &theme);
        assert_eq!(rendered_inline.lines.len(), 2);

        let escaped_bs_md = prepare_chat_markdown("a\\\\\nb");
        let rendered_escaped_bs = kerm_tui::render_markdown(&escaped_bs_md, &theme);
        assert_eq!(rendered_escaped_bs.lines.len(), 2);

        let hard_bs_md = prepare_chat_markdown("a\\\nb");
        let rendered_hard_bs = kerm_tui::render_markdown(&hard_bs_md, &theme);
        assert_eq!(rendered_hard_bs.lines.len(), 2);

        let quote_md = prepare_chat_markdown("> a\n> b");
        let rendered_quote = kerm_tui::render_markdown(&quote_md, &theme);
        assert_eq!(rendered_quote.lines.len(), 2);

        let list_md = prepare_chat_markdown("- a\n- b");
        let rendered_list = kerm_tui::render_markdown(&list_md, &theme);
        assert_eq!(rendered_list.lines.len(), 2);

        let code_md = prepare_chat_markdown("```rs\nlet x = 1;\nlet y = 2;\n```");
        let rendered_code = kerm_tui::render_markdown(&code_md, &theme);
        let code_lines: Vec<String> = rendered_code
            .lines
            .iter()
            .map(ToString::to_string)
            .collect();
        assert!(code_lines.iter().any(|l| l == "let x = 1;"));
        assert!(code_lines.iter().any(|l| l == "let y = 2;"));
    }
}
