//! Text sanitization and local IANA timezone-aware timestamp formatting (`HH:MM`, `YYYY-MM-DD`).

use std::cell::RefCell;

use jiff::{Timestamp, Zoned, tz::TimeZone};

thread_local! {
    static TEST_TIMEZONE: RefCell<Option<TimeZone>> = const { RefCell::new(None) };
}

/// Warms the process's system IANA timezone before multi-threaded runtimes start.
pub fn init_local_offset() {
    let _ = TimeZone::system();
}

/// Runs `f` with the current thread's local formatting timezone temporarily overridden to the
/// named IANA timezone (e.g. `"Europe/Zurich"`).
///
/// Restores the previous thread-local override even if `f` panics.
///
/// # Errors
///
/// Returns an error description if `iana_name` is not a recognized IANA timezone identifier.
pub fn with_timezone_override<R>(iana_name: &str, f: impl FnOnce() -> R) -> Result<R, String> {
    struct ResetGuard(Option<TimeZone>);
    impl Drop for ResetGuard {
        fn drop(&mut self) {
            TEST_TIMEZONE.with(|slot| {
                slot.replace(self.0.take());
            });
        }
    }

    let tz = TimeZone::get(iana_name).map_err(|err| err.to_string())?;
    let prev = TEST_TIMEZONE.with(|slot| slot.replace(Some(tz)));
    let _guard = ResetGuard(prev);
    Ok(f())
}

/// Formats a Unix millisecond timestamp as local `HH:MM` (or `--:--` if out of range).
#[must_use]
pub fn format_hhmm(timestamp_ms: i64) -> String {
    format_local(timestamp_ms, "--:--", |dt| {
        format!("{:02}:{:02}", dt.hour(), dt.minute())
    })
}

/// Formats a Unix millisecond timestamp as local `YYYY-MM-DD` (or `----/--/--` if out of range).
#[must_use]
pub fn format_date(timestamp_ms: i64) -> String {
    format_local(timestamp_ms, "----/--/--", |dt| {
        format!("{:04}-{:02}-{:02}", dt.year(), dt.month(), dt.day())
    })
}

fn format_local(
    timestamp_ms: i64,
    fallback: &str,
    format: impl FnOnce(&Zoned) -> String,
) -> String {
    zoned_datetime(timestamp_ms).map_or_else(|| fallback.to_owned(), |dt| format(&dt))
}

fn zoned_datetime(timestamp_ms: i64) -> Option<Zoned> {
    match Timestamp::from_millisecond(timestamp_ms) {
        Ok(ts) => Some(ts.to_zoned(active_timezone())),
        Err(err) => {
            tracing::debug!(timestamp_ms, error = %err, "timestamp out of supported range");
            None
        }
    }
}

fn active_timezone() -> TimeZone {
    TEST_TIMEZONE
        .with(|slot| slot.borrow().clone())
        .unwrap_or_else(TimeZone::system)
}

/// Strips ANSI/OSC escape sequences and all C0/C1 control characters for single-line UI labels.
#[must_use]
pub fn sanitize_terminal_text(input: &str) -> String {
    sanitize_inner(input, false, SanitizeMode::Display)
}

/// Strips ANSI/OSC escape sequences and C0/C1 control characters while preserving `\n`.
#[must_use]
pub fn sanitize_multiline_text(input: &str) -> String {
    sanitize_inner(input, true, SanitizeMode::Display)
}

/// Strips ANSI/OSC escape sequences and C0/C1 control characters from pasted user input while
/// preserving legitimate Unicode (combining marks, ZWNJ/ZWJ, variation selectors, Unicode spaces).
#[must_use]
pub fn sanitize_pasted_text(input: &str, allow_newlines: bool) -> String {
    sanitize_inner(input, allow_newlines, SanitizeMode::Paste)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SanitizeMode {
    Display,
    Paste,
}

fn sanitize_inner(input: &str, allow_newlines: bool, mode: SanitizeMode) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut col = 0_usize;
    let expand_tabs = allow_newlines && mode == SanitizeMode::Display;

    while let Some(ch) = chars.next() {
        match ch {
            '\x1b' => skip_esc_sequence(&mut chars),
            '\u{009b}' => skip_csi_sequence(&mut chars),
            '\r' if expand_tabs && chars.peek() == Some(&'\n') => {
                chars.next();
                out.push('\n');
                col = 0;
            }
            '\n' if allow_newlines => {
                out.push('\n');
                col = 0;
            }
            '\t' if expand_tabs => {
                let spaces = 4 - (col % 4);
                for _ in 0..spaces {
                    out.push(' ');
                }
                col += spaces;
            }
            '\t' | '\n' | '\r' => {
                out.push(' ');
                col += 1;
            }
            c if c.is_control() => {}
            c if mode == SanitizeMode::Display => push_display_char(&mut out, c, &mut col),
            c => {
                out.push(c);
                col += 1;
            }
        }
    }
    out
}

fn push_display_char(out: &mut String, ch: char, col: &mut usize) {
    if is_unicode_space(ch) {
        out.push(' ');
        *col += 1;
    } else if ('\u{0300}'..='\u{036f}').contains(&ch) {
        if let Some(prev) = out.pop() {
            out.push(compose_latin_nfd(prev, ch).unwrap_or(prev));
        }
    } else if !is_width_hazard(ch) {
        out.push(ch);
        *col += 1;
    }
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
        '\u{200b}'..='\u{200c}'
            | '\u{200e}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}'
    )
}

#[cfg(test)]
mod tests {
    use super::{
        format_date, format_hhmm, sanitize_multiline_text, sanitize_pasted_text,
        sanitize_terminal_text, with_timezone_override,
    };

    #[test]
    fn sanitize_multiline_expands_tabs_to_four_col_stops_and_normalizes_crlf() {
        assert_eq!(sanitize_multiline_text("\ta"), "    a");
        assert_eq!(sanitize_multiline_text("a\tb"), "a   b");
        assert_eq!(sanitize_multiline_text("ab\tc"), "ab  c");
        assert_eq!(sanitize_multiline_text("abcd\te"), "abcd    e");
        assert_eq!(sanitize_multiline_text("a\tb\r\n\tc\rd"), "a   b\n    c d");
    }

    #[test]
    fn strips_ansi_and_osc_escape_sequences() {
        let dirty = "\x1b[31mAlice\x1b[0m\x1b]0;evil\x07\tdev";
        assert_eq!(sanitize_terminal_text(dirty), "Alice dev");
    }

    #[test]
    fn preserves_zwj_and_vs16_emojis_while_stripping_bidi_and_escapes() {
        assert_eq!(sanitize_terminal_text("👨‍👩‍👧‍👦 👩‍💻"), "👨‍👩‍👧‍👦 👩‍💻");
        assert_eq!(sanitize_terminal_text("❤️ ⚠️ 🖼️"), "❤️ ⚠️ 🖼️");
        let dirty = "\x1b[31m❤️\x1b[0m \u{202e}spoof\u{200b}\u{feff}\x07 👩‍💻";
        assert_eq!(sanitize_terminal_text(dirty), "❤️ spoof 👩‍💻");
    }

    #[test]
    fn sanitize_pasted_text_preserves_unicode_and_strips_terminal_controls() {
        let input = "\x1b[31mn\u{0303} o\u{0301} a\u{030a}\x1b[0m\tمی\u{200c}خواهم\n👨‍👩‍👧‍👦\u{fe0f}\u{fe0e}\u{00a0}\x00\x07\x7f\u{009b}1m\x1b]0;evil\x07end";
        assert_eq!(
            sanitize_pasted_text(input, true),
            "n\u{0303} o\u{0301} a\u{030a} می\u{200c}خواهم\n👨‍👩‍👧‍👦\u{fe0f}\u{fe0e}\u{00a0}end"
        );
        assert_eq!(
            sanitize_pasted_text(input, false),
            "n\u{0303} o\u{0301} a\u{030a} می\u{200c}خواهم 👨‍👩‍👧‍👦\u{fe0f}\u{fe0e}\u{00a0}end"
        );
    }

    #[test]
    fn historical_timestamps_use_dst_offset_for_instant() -> Result<(), String> {
        let cases = [
            (1_768_516_200_000, "2026-01-15", "23:30"),
            (1_784_154_600_000, "2026-07-16", "00:30"),
            (1_774_737_000_000, "2026-03-28", "23:30"),
            (1_774_823_400_000, "2026-03-30", "00:30"),
            (1_792_881_000_000, "2026-10-25", "00:30"),
            (1_792_967_400_000, "2026-10-25", "23:30"),
            (i64::MAX, "----/--/--", "--:--"),
        ];

        with_timezone_override("Europe/Zurich", || {
            for (ts_ms, expected_date, expected_hhmm) in cases {
                assert_eq!(format_date(ts_ms), expected_date, "ts_ms={ts_ms}");
                assert_eq!(format_hhmm(ts_ms), expected_hhmm, "ts_ms={ts_ms}");
            }
        })
    }
}
