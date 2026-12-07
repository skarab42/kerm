//! Message text formatting helpers (terminal sanitization, Unicode emoji shortcodes, and local timestamps).

use std::sync::OnceLock;

use time::{OffsetDateTime, UtcOffset, macros::format_description};

static LOCAL_OFFSET: OnceLock<UtcOffset> = OnceLock::new();

/// Captures the process's local UTC offset before multi-threaded runtimes start.
///
/// On Unix, `time::UtcOffset::current_local_offset()` fails in multi-threaded processes,
/// so calling this once in `fn main()` before constructing Tokio preserves local timestamps.
pub(crate) fn init_local_offset() {
    let _ =
        LOCAL_OFFSET.get_or_init(|| UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC));
}

/// Strips ANSI/OSC escape sequences and all C0/C1 control characters for single-line UI labels.
#[must_use]
pub(crate) fn sanitize_terminal_text(input: &str) -> String {
    sanitize_inner(input, false)
}

/// Strips ANSI/OSC escape sequences and C0/C1 control characters while preserving `\n` for Markdown.
#[must_use]
pub(crate) fn sanitize_multiline_text(input: &str) -> String {
    sanitize_inner(input, true)
}

fn sanitize_inner(input: &str, allow_newlines: bool) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '\x1b' => skip_esc_sequence(&mut chars),
            '\u{009b}' => skip_csi_sequence(&mut chars),
            '\n' if allow_newlines => out.push('\n'),
            '\t' | '\n' | '\r' => out.push(' '),
            c if is_unicode_space(c) => out.push(' '),
            c if ('\u{0300}'..='\u{036f}').contains(&c) => {
                if let Some(prev) = out.pop() {
                    out.push(compose_latin_nfd(prev, c).unwrap_or(prev));
                }
            }
            c if c.is_control() || is_width_hazard(c) => {}
            c => out.push(c),
        }
    }
    out
}

const fn is_unicode_space(ch: char) -> bool {
    matches!(
        ch,
        '\u{00a0}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

/// Composes common macOS NFD Latin base + combining diacritic pairs into single NFC codepoints
/// so `unicode-width` and `ConPTY`/`xterm.js` agree on cell width.
const fn compose_latin_nfd(base: char, mark: char) -> Option<char> {
    match (base, mark) {
        ('a', '\u{0300}') => Some('à'),
        ('a', '\u{0301}') => Some('á'),
        ('a', '\u{0302}') => Some('â'),
        ('a', '\u{0308}') => Some('ä'),
        ('c', '\u{0327}') => Some('ç'),
        ('e', '\u{0300}') => Some('è'),
        ('e', '\u{0301}') => Some('é'),
        ('e', '\u{0302}') => Some('ê'),
        ('e', '\u{0308}') => Some('ë'),
        ('i', '\u{0302}') => Some('î'),
        ('i', '\u{0308}') => Some('ï'),
        ('o', '\u{0302}') => Some('ô'),
        ('o', '\u{0308}') => Some('ö'),
        ('u', '\u{0300}') => Some('ù'),
        ('u', '\u{0302}') => Some('û'),
        ('u', '\u{0308}') => Some('ü'),
        ('A', '\u{0300}') => Some('À'),
        ('A', '\u{0302}') => Some('Â'),
        ('C', '\u{0327}') => Some('Ç'),
        ('E', '\u{0300}') => Some('È'),
        ('E', '\u{0301}') => Some('É'),
        ('E', '\u{0302}') => Some('Ê'),
        _ => None,
    }
}

const fn is_width_hazard(ch: char) -> bool {
    matches!(
        ch,
        '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'
            | '\u{2066}'..='\u{2069}'
            | '\u{fe0e}'..='\u{fe0f}'
            | '\u{feff}'
    )
}

fn skip_esc_sequence(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    match chars.peek().copied() {
        Some('[') => {
            chars.next();
            skip_csi_sequence(chars);
        }
        Some(']') => {
            chars.next();
            skip_osc_sequence(chars);
        }
        Some(_) => {
            chars.next();
        }
        None => {}
    }
}

fn skip_csi_sequence(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    for ch in chars.by_ref() {
        if ('@'..='~').contains(&ch) {
            break;
        }
    }
}

fn skip_osc_sequence(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    while let Some(ch) = chars.next() {
        if ch == '\x07' {
            break;
        }
        if ch == '\x1b' && chars.peek() == Some(&'\\') {
            chars.next();
            break;
        }
    }
}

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
    let fmt = format_description!("[hour]:[minute]");
    offset_datetime(unix_ms)
        .and_then(|dt| dt.format(&fmt).ok())
        .unwrap_or_else(|| "--:--".to_owned())
}

/// Formats a Unix millisecond timestamp as `YYYY-MM-DD` in the local offset (fallback UTC).
#[must_use]
pub(crate) fn format_date(unix_ms: u64) -> String {
    let fmt = format_description!("[year]-[month]-[day]");
    offset_datetime(unix_ms)
        .and_then(|dt| dt.format(&fmt).ok())
        .unwrap_or_else(|| "----/--/--".to_owned())
}

fn offset_datetime(unix_ms: u64) -> Option<OffsetDateTime> {
    let nanos = i128::from(unix_ms).checked_mul(1_000_000)?;
    let utc = OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()?;
    let offset =
        *LOCAL_OFFSET.get_or_init(|| UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC));
    Some(utc.to_offset(offset))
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
        let hhmm = format_hhmm(1_765_026_000_000);
        let date = format_date(1_765_026_000_000);
        assert_eq!(hhmm.len(), 5);
        assert_eq!(date.len(), 10);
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
