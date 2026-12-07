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
            c if c.is_control() || is_width_hazard(c) => {}
            c => out.push(c),
        }
    }
    out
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
        format_date, format_hhmm, replace_shortcodes, sanitize_multiline_text,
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
}
