//! Terminal-safe emoji shortcode resolution and text formatting over [`kerm_app::emoji`].
//!
//! Applies [`crate::text::sanitize_terminal_text`] and [`crate::text::sanitize_multiline_text`]
//! so NFD combining marks, NBSP/NNBSP, and zero-width terminal width hazards never reach Ratatui
//! spans.

pub use kerm_app::emoji::{replace_shortcodes, replace_shortcodes_multiline};

use crate::text::{sanitize_multiline_text, sanitize_terminal_text};

/// Resolves a single emoji shortcode (without surrounding colons) to its terminal-sanitized
/// Unicode glyph, falling back to a sanitized `:shortcode:` literal for unknown shortcodes.
#[must_use]
pub fn resolve_shortcode_glyph(shortcode: &str) -> String {
    sanitize_terminal_text(&kerm_app::emoji::resolve_shortcode_glyph(shortcode))
}

/// Formats single-line TUI text by resolving `:shortcode:` emojis and sanitizing terminal
/// control/ANSI sequences and cell-width hazards.
#[must_use]
pub fn format_inline_text(raw: &str) -> String {
    sanitize_terminal_text(&replace_shortcodes(raw))
}

/// Formats multiline TUI text by sanitizing terminal control/ANSI sequences and cell-width
/// hazards, then resolving `:shortcode:` emojis outside code blocks, inline code spans, and URLs.
#[must_use]
pub fn format_multiline_text(raw: &str) -> String {
    replace_shortcodes_multiline(&sanitize_multiline_text(raw))
}

#[cfg(test)]
mod tests {
    use super::{format_inline_text, format_multiline_text, resolve_shortcode_glyph};

    #[test]
    fn format_inline_text_applies_terminal_width_hazard_sanitization() {
        assert_eq!(
            format_inline_text(
                "Cafe\u{0301}\u{00a0}10\u{202f}€ :rocket:\u{200b}\u{200c}\u{2060}\u{feff}"
            ),
            "Café 10 € 🚀"
        );
    }

    #[test]
    fn format_multiline_text_applies_terminal_width_hazard_sanitization() {
        let input = "Cafe\u{0301}\u{00a0}:fire:\u{200b}\u{200c}\r\n\t10\u{202f}€\u{2060}\u{feff}\n```\n:rocket:\n```";
        assert_eq!(
            format_multiline_text(input),
            "Café 🔥\n    10 €\n```\n:rocket:\n```"
        );
    }

    #[test]
    fn resolve_shortcode_glyph_sanitizes_terminal_width_hazards() {
        assert_eq!(resolve_shortcode_glyph("rocket"), "🚀");
        assert_eq!(
            resolve_shortcode_glyph("cafe\u{0301}\u{00a0}\u{200b}\u{200c}\u{2060}\u{feff}"),
            ":café :"
        );
    }
}
