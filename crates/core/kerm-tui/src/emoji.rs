//! Single-source-of-truth emoji shortcode resolution and terminal-safe text formatting.
//!
//! Strictly locale-agnostic and zero artificial padding: emojis keep their standard Unicode
//! representation (including ZWJ sequences and VS15/VS16 selectors) while control/ANSI escapes
//! and spoofing width hazards are stripped.

use crate::text::{sanitize_multiline_text, sanitize_terminal_text};

/// Resolves a single emoji shortcode (without surrounding colons) to its sanitized Unicode glyph,
/// falling back to a sanitized `:shortcode:` literal for custom or unknown shortcodes.
#[must_use]
pub fn resolve_shortcode_glyph(shortcode: &str) -> String {
    emojis::get_by_shortcode(shortcode).map_or_else(
        || format!(":{}:", sanitize_terminal_text(shortcode)),
        |e| sanitize_terminal_text(e.as_str()),
    )
}

/// Replaces standard `:shortcode:` tokens with Unicode emojis via [`emojis`].
///
/// Unknown or workspace-custom shortcodes (such as `:kchat:`) are preserved verbatim.
#[must_use]
pub fn replace_shortcodes(input: &str) -> String {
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

/// Formats single-line TUI text by resolving `:shortcode:` emojis and sanitizing terminal
/// control/ANSI sequences without inserting artificial spacing.
#[must_use]
pub fn format_inline_text(raw: &str) -> String {
    sanitize_terminal_text(&replace_shortcodes(raw))
}

/// Formats multiline TUI text by resolving `:shortcode:` emojis and sanitizing terminal
/// control/ANSI sequences (preserving `\n`) without inserting artificial spacing.
#[must_use]
pub fn format_multiline_text(raw: &str) -> String {
    sanitize_multiline_text(&replace_shortcodes(raw))
}

fn is_valid_shortcode(candidate: &str) -> bool {
    !candidate.is_empty()
        && candidate.len() <= 64
        && candidate
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+'))
}

#[cfg(test)]
mod tests {
    use super::{
        format_inline_text, format_multiline_text, replace_shortcodes, resolve_shortcode_glyph,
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
    fn format_inline_and_multiline_preserve_single_spacing_and_zwj_vs16() {
        assert_eq!(
            format_inline_text("Coucou ! 👋 Comment"),
            "Coucou ! 👋 Comment"
        );
        assert_eq!(
            format_inline_text("deploy :rocket: \x1b[31mprod\x1b[0m"),
            "deploy 🚀 prod"
        );
        assert_eq!(format_inline_text("👨‍👩‍👧‍👦 ❤️ ⚠️ 🖼️"), "👨‍👩‍👧‍👦 ❤️ ⚠️ 🖼️");
        assert_eq!(
            format_multiline_text("line1 :rocket:\n\x1b[31mline2\x1b[0m ❤️"),
            "line1 🚀\nline2 ❤️"
        );
    }
}
