//! Chat-specific text formatting (emoji shortcodes & wide-emoji padding) plus `kerm-tui` text helpers.

pub(crate) use kerm_tui::{init_local_offset, sanitize_multiline_text, sanitize_terminal_text};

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

#[cfg(test)]
mod tests {
    use super::{
        format_date, format_hhmm, pad_inline_emojis, replace_shortcodes, sanitize_multiline_text,
        sanitize_terminal_text,
    };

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
}
