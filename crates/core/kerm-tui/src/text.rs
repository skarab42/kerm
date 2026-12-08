//! Terminal text sanitization, Unicode-width truncation, and local `HH:MM` timestamp formatting.

use std::sync::OnceLock;

use ratatui::text::Span;
use time::{OffsetDateTime, UtcOffset, macros::format_description};
use unicode_segmentation::UnicodeSegmentation;

static LOCAL_OFFSET: OnceLock<UtcOffset> = OnceLock::new();

/// Captures the process's local UTC offset before multi-threaded runtimes start.
pub fn init_local_offset() {
    let _ =
        LOCAL_OFFSET.get_or_init(|| UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC));
}

/// Formats a Unix millisecond timestamp as local `HH:MM` (or `--:--` if out of range).
#[must_use]
pub fn format_hhmm(timestamp_ms: i64) -> String {
    let fmt = format_description!("[hour]:[minute]");
    offset_datetime(timestamp_ms)
        .and_then(|dt| dt.format(&fmt).ok())
        .unwrap_or_else(|| "--:--".to_owned())
}

/// Formats a Unix millisecond timestamp as local `YYYY-MM-DD` (or `----/--/--` if out of range).
#[must_use]
pub fn format_date(timestamp_ms: i64) -> String {
    let fmt = format_description!("[year]-[month]-[day]");
    offset_datetime(timestamp_ms)
        .and_then(|dt| dt.format(&fmt).ok())
        .unwrap_or_else(|| "----/--/--".to_owned())
}

fn offset_datetime(timestamp_ms: i64) -> Option<OffsetDateTime> {
    let nanos = i128::from(timestamp_ms).checked_mul(1_000_000)?;
    let utc = OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()?;
    let offset =
        *LOCAL_OFFSET.get_or_init(|| UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC));
    Some(utc.to_offset(offset))
}

/// Strips ANSI/OSC escape sequences and all C0/C1 control characters for single-line UI labels.
#[must_use]
pub fn sanitize_terminal_text(input: &str) -> String {
    sanitize_inner(input, false)
}

/// Strips ANSI/OSC escape sequences and C0/C1 control characters while preserving `\n`.
#[must_use]
pub fn sanitize_multiline_text(input: &str) -> String {
    sanitize_inner(input, true)
}

/// Truncates `text` to fit within `max_width` display cells, appending `…` when clipped.
#[must_use]
pub fn truncate_to_width(text: &str, max_width: usize) -> String {
    if max_width == 0 {
        return String::new();
    }
    if Span::raw(text).width() <= max_width {
        return text.to_owned();
    }
    if max_width == 1 {
        return "…".to_owned();
    }
    let budget = max_width.saturating_sub(1);
    let mut out = String::new();
    let mut used = 0;
    for grapheme in text.graphemes(true) {
        let w = Span::raw(grapheme).width();
        if used + w > budget {
            break;
        }
        out.push_str(grapheme);
        used += w;
    }
    out.push('…');
    out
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

fn skip_esc_sequence(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    match chars.peek().copied() {
        Some('[') => {
            chars.next();
            skip_csi_sequence(chars);
        }
        Some(']') => {
            chars.next();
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

const fn is_unicode_space(ch: char) -> bool {
    matches!(
        ch,
        '\u{00a0}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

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

#[cfg(test)]
mod tests {
    use ratatui::text::Span;

    use super::{sanitize_terminal_text, truncate_to_width};

    #[test]
    fn strips_ansi_and_osc_escape_sequences() {
        let dirty = "\x1b[31mAlice\x1b[0m\x1b]0;evil\x07\tdev";
        assert_eq!(sanitize_terminal_text(dirty), "Alice dev");
    }

    #[test]
    fn truncates_to_display_width_with_ellipsis() {
        assert_eq!(truncate_to_width("standup-architecture", 10), "standup-a…");
        assert_eq!(truncate_to_width("short", 10), "short");
    }

    #[test]
    fn truncates_without_splitting_grapheme_clusters() {
        let skin = truncate_to_width("ab👍🏽cd", 5);
        assert_eq!(skin, "ab👍🏽…");
        assert!(Span::raw(&skin).width() <= 5);

        let skin_tight = truncate_to_width("ab👍🏽cd", 4);
        assert_eq!(skin_tight, "ab…");
        assert!(Span::raw(&skin_tight).width() <= 4);

        let flag = truncate_to_width("🇫🇷abc", 4);
        assert_eq!(flag, "🇫🇷a…");
        assert!(Span::raw(&flag).width() <= 4);

        let flag_tight = truncate_to_width("🇫🇷abc", 2);
        assert_eq!(flag_tight, "…");
        assert!(Span::raw(&flag_tight).width() <= 2);

        let combining = truncate_to_width("α\u{0301}β\u{0301}γ", 2);
        assert_eq!(combining, "α\u{0301}…");
        assert!(Span::raw(&combining).width() <= 2);
    }
}
