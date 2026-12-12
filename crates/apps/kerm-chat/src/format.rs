//! Chat-specific text formatting (emoji shortcodes, presence labels & wide-emoji padding) plus `kerm-tui` text helpers.

use kerm_chat_api::models::user::PresenceState;
pub(crate) use kerm_tui::{init_local_offset, sanitize_multiline_text, sanitize_terminal_text};
use rust_i18n::t;

/// Pads wide Unicode emoji glyphs in rendered message text so terminals that advance the cursor
/// by 1 cell for 2-cell emojis do not visually glue the emoji onto the following word.
#[must_use]
pub(crate) fn pad_inline_emojis(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        out.push(ch);
        if is_wide_emoji(ch) {
            match chars.peek().copied() {
                Some(' ') => out.push(' '),
                Some(next) if next.is_alphanumeric() => out.push_str("  "),
                _ => {}
            }
        }
    }
    out
}

const fn is_wide_emoji(ch: char) -> bool {
    let cp = ch as u32;
    cp >= 0x1F300 || matches!(cp, 0x2600..=0x27BF)
}

/// Resolves a single emoji shortcode (without surrounding colons) to its sanitized Unicode glyph,
/// falling back to a sanitized `:shortcode:` literal for custom or unknown shortcodes.
#[must_use]
pub(crate) fn resolve_shortcode_glyph(shortcode: &str) -> String {
    emojis::get_by_shortcode(shortcode).map_or_else(
        || format!(":{}:", sanitize_terminal_text(shortcode)),
        |e| sanitize_terminal_text(e.as_str()),
    )
}

/// Replaces standard `:shortcode:` tokens with Unicode emojis via [`emojis`].
///
/// Unknown or workspace-custom shortcodes (such as `:kchat:`) are preserved verbatim.
#[must_use]
pub(crate) fn replace_shortcodes(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(start) = rest.find(':') {
        output.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];

        if let Some(end) = after_start.find(':') {
            let candidate = &after_start[..end];
            if is_valid_shortcode(candidate)
                && let Some(emoji) = emojis::get_by_shortcode(candidate)
            {
                output.push_str(emoji.as_str());
                rest = &after_start[end + 1..];
                continue;
            }
        }

        output.push(':');
        rest = after_start;
    }

    output.push_str(rest);
    output
}

fn is_valid_shortcode(candidate: &str) -> bool {
    !candidate.is_empty()
        && candidate.len() <= 64
        && candidate
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+'))
}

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

/// Formats single-line chat text by resolving `:shortcode:` emojis, sanitizing control/ANSI
/// sequences, and padding wide emojis so terminals do not glue them onto following words.
#[must_use]
pub(crate) fn format_chat_inline(raw: &str) -> String {
    pad_inline_emojis(&sanitize_terminal_text(&replace_shortcodes(raw)))
}

/// Prepares a raw chat message for Markdown rendering by resolving `:shortcode:` emojis,
/// sanitizing control/ANSI sequences (normalizing newlines to `\n`), padding wide emojis,
/// and preserving single newlines as `CommonMark` hard line breaks.
#[must_use]
pub(crate) fn prepare_chat_markdown(raw: &str) -> String {
    let body = pad_inline_emojis(&sanitize_multiline_text(&replace_shortcodes(raw)));
    preserve_chat_newlines(&body)
}

/// Converts single newlines (`\n`) outside fenced/indented code blocks into `CommonMark` hard
/// line breaks (`"  \n"`) so chat messages break on every newline like Mattermost / kChat.
#[must_use]
pub(crate) fn preserve_chat_newlines(sanitized: &str) -> String {
    let lines: Vec<&str> = sanitized.split('\n').collect();
    let mut out = String::with_capacity(sanitized.len() + lines.len() * 2);
    let mut active_fence: Option<(char, usize)> = None;
    let mut prev_was_blank = true;
    let mut in_indented_code = false;

    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        out.push_str(line);

        if let Some((fence_char, fence_len)) = active_fence {
            if is_closing_fence(line, fence_char, fence_len) {
                active_fence = None;
                prev_was_blank = false;
            }
            continue;
        }
        if let Some(fence) = parse_opening_fence(line) {
            active_fence = Some(fence);
            prev_was_blank = false;
            in_indented_code = false;
            continue;
        }
        if line.trim().is_empty() {
            prev_was_blank = true;
            in_indented_code = false;
            continue;
        }
        if (prev_was_blank || in_indented_code) && is_indented_code_line(line) {
            in_indented_code = true;
            prev_was_blank = false;
            continue;
        }

        prev_was_blank = false;
        in_indented_code = false;
        if let Some(next) = lines.get(idx + 1)
            && should_append_hard_break(line, next)
        {
            out.push_str("  ");
        }
    }

    out
}

fn strip_up_to_three_spaces(line: &str) -> Option<&str> {
    let spaces = line.bytes().take_while(|&b| b == b' ').count();
    (spaces <= 3).then(|| &line[spaces..])
}

fn parse_opening_fence(line: &str) -> Option<(char, usize)> {
    let rest = strip_up_to_three_spaces(line)?;
    let fence_char = rest.chars().next()?;
    if !matches!(fence_char, '`' | '~') {
        return None;
    }
    let fence_len = rest.bytes().take_while(|&b| b == fence_char as u8).count();
    if fence_len < 3 {
        return None;
    }
    if fence_char == '`' && rest[fence_len..].contains('`') {
        return None;
    }
    Some((fence_char, fence_len))
}

fn is_closing_fence(line: &str, fence_char: char, min_len: usize) -> bool {
    let Some(rest) = strip_up_to_three_spaces(line) else {
        return false;
    };
    let fence_len = rest.bytes().take_while(|&b| b == fence_char as u8).count();
    fence_len >= min_len && rest[fence_len..].trim().is_empty()
}

fn is_indented_code_line(line: &str) -> bool {
    line.starts_with("    ") || line.starts_with('\t')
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

fn ends_with_unescaped_backslash(line: &str) -> bool {
    line.bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 1
}

fn should_append_hard_break(line: &str, next: &str) -> bool {
    if next.trim().is_empty() || parse_opening_fence(next).is_some() {
        return false;
    }
    if line.ends_with("  ") || ends_with_unescaped_backslash(line) {
        return false;
    }
    if line.trim_start().starts_with('|') || is_atx_heading(line) || is_thematic_break(line) {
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
        format_chat_inline, format_date, format_hhmm, pad_inline_emojis, prepare_chat_markdown,
        presence_label, preserve_chat_newlines, replace_shortcodes, resolve_shortcode_glyph,
        sanitize_multiline_text, sanitize_terminal_text,
    };

    #[test]
    fn resolves_shortcode_glyph_and_sanitizes_unknown_shortcodes() {
        assert_eq!(resolve_shortcode_glyph("rocket"), "🚀");
        assert_eq!(resolve_shortcode_glyph("+1"), "👍");
        assert_eq!(resolve_shortcode_glyph("kchat"), ":kchat:");
        assert_eq!(
            resolve_shortcode_glyph("bad\x1b]52;c;ZGF0YQ==\x07code"),
            ":badcode:"
        );
    }

    #[test]
    fn replaces_standard_shortcodes_and_preserves_custom_ones() {
        assert_eq!(replace_shortcodes("Hello :rocket:!"), "Hello 🚀!");
        assert_eq!(
            replace_shortcodes("Keep :kchat: and :+1:"),
            "Keep :kchat: and 👍"
        );
        assert_eq!(replace_shortcodes("14:23:00"), "14:23:00");
    }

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
    fn pads_inline_emojis_before_words_without_affecting_punctuation() {
        assert_eq!(pad_inline_emojis("🤩 hahaha"), "🤩  hahaha");
        assert_eq!(pad_inline_emojis("🤩hahaha"), "🤩  hahaha");
        assert_eq!(pad_inline_emojis("Hello 🚀!"), "Hello 🚀!");
    }

    #[test]
    fn format_chat_inline_resolves_shortcodes_sanitizes_and_pads_wide_emojis() {
        assert_eq!(format_chat_inline("✅ Release"), "✅  Release");
        assert_eq!(
            format_chat_inline("Coucou ! 👋 Comment"),
            "Coucou ! 👋  Comment"
        );
        assert_eq!(
            format_chat_inline("deploy :rocket: \x1b[31mprod\x1b[0m"),
            "deploy 🚀  prod"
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
    fn prepare_chat_markdown_renders_inline_lists_blockquotes_and_fences_cleanly() {
        let inline_md = prepare_chat_markdown("**a**\n`b`");
        let rendered_inline = tui_markdown::from_str(&inline_md);
        assert_eq!(rendered_inline.lines.len(), 2);

        let escaped_bs_md = prepare_chat_markdown("a\\\\\nb");
        let rendered_escaped_bs = tui_markdown::from_str(&escaped_bs_md);
        assert_eq!(rendered_escaped_bs.lines.len(), 2);

        let hard_bs_md = prepare_chat_markdown("a\\\nb");
        let rendered_hard_bs = tui_markdown::from_str(&hard_bs_md);
        assert_eq!(rendered_hard_bs.lines.len(), 2);

        let quote_md = prepare_chat_markdown("> a\n> b");
        let rendered_quote = tui_markdown::from_str(&quote_md);
        assert_eq!(rendered_quote.lines.len(), 2);

        let list_md = prepare_chat_markdown("- a\n- b");
        let rendered_list = tui_markdown::from_str(&list_md);
        assert_eq!(rendered_list.lines.len(), 2);

        let code_md = prepare_chat_markdown("```rs\nlet x = 1;\nlet y = 2;\n```");
        let rendered_code = tui_markdown::from_str(&code_md);
        let code_lines: Vec<String> = rendered_code
            .lines
            .iter()
            .map(ToString::to_string)
            .collect();
        assert!(code_lines.iter().any(|l| l == "let x = 1;"));
        assert!(code_lines.iter().any(|l| l == "let y = 2;"));
    }
}
