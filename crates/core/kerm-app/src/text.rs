//! Unicode-safe text sanitization, path/URL display helpers, and local IANA timezone-aware
//! timestamp formatting (`HH:MM`, `YYYY-MM-DD`).

use std::{
    cell::RefCell,
    time::{SystemTime, UNIX_EPOCH},
};

use jiff::{Timestamp, Zoned, tz::TimeZone};

thread_local! {
    static TEST_TIMEZONE: RefCell<Option<TimeZone>> = const { RefCell::new(None) };
}

/// Warms the process's system IANA timezone before multi-threaded runtimes start.
pub fn init_local_offset() {
    let _ = TimeZone::system();
}

/// Returns the current UTC Unix timestamp in milliseconds, or `0` if the system clock precedes
/// `UNIX_EPOCH`.
#[must_use]
pub fn current_unix_ms() -> u64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(elapsed) => u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
        Err(err) => {
            tracing::warn!(error = %err, "system clock precedes UNIX_EPOCH");
            0
        }
    }
}

/// Returns the active local timezone's current UTC offset in seconds (respecting
/// [`with_timezone_override`] in tests).
#[must_use]
pub fn local_utc_offset_seconds() -> i32 {
    Timestamp::now()
        .to_zoned(active_timezone())
        .offset()
        .seconds()
}

/// Returns today's local civil date in the active timezone (respecting
/// [`with_timezone_override`] in tests).
#[must_use]
pub fn local_today() -> jiff::civil::Date {
    Timestamp::now().to_zoned(active_timezone()).date()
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

/// Sanitizes single-line display text while preserving legitimate Unicode.
///
/// Strips ANSI/OSC escape sequences, C0/C1 control characters, and `BiDi` override/isolate
/// characters while preserving combining diacritics, NBSP `\u{00a0}`/`\u{202f}`, ZWNJ
/// `\u{200c}`, ZWJ, and variation selectors.
#[must_use]
pub fn sanitize_display_text(input: &str) -> String {
    sanitize_text_with(input, false, false, push_unicode_display_char)
}

/// Multiline variant of [`sanitize_display_text`]: preserves `\n`, normalizes `\r\n` to `\n`,
/// and expands `\t` to 4-column tab stops while keeping combining marks, NBSP, and ZWNJ intact.
#[must_use]
pub fn sanitize_display_multiline_text(input: &str) -> String {
    sanitize_text_with(input, true, true, push_unicode_display_char)
}

/// Strips ANSI/OSC escape sequences and C0/C1 control characters from pasted user input while
/// preserving legitimate Unicode (combining marks, ZWNJ/ZWJ, variation selectors, Unicode spaces).
#[must_use]
pub fn sanitize_pasted_text(input: &str, allow_newlines: bool) -> String {
    sanitize_text_with(input, allow_newlines, false, |out, c, col| {
        out.push(c);
        *col += 1;
    })
}

/// Low-level ANSI/OSC/control-character stripper parameterized by a per-character output callback.
///
/// Used by [`sanitize_display_text`], [`sanitize_pasted_text`], and terminal-specific sanitizers
/// in `kerm-tui` without duplicating escape-sequence parsing.
#[must_use]
pub fn sanitize_text_with(
    input: &str,
    allow_newlines: bool,
    expand_tabs: bool,
    mut push_char: impl FnMut(&mut String, char, &mut usize),
) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut col = 0_usize;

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
            c => push_char(&mut out, c, &mut col),
        }
    }
    out
}

fn push_unicode_display_char(out: &mut String, ch: char, col: &mut usize) {
    if !is_bidi_override(ch) {
        out.push(ch);
        *col += 1;
    }
}

/// Returns `true` for Unicode bidirectional formatting/override/isolate characters that can spoof
/// visual reading order in UI labels.
#[must_use]
pub const fn is_bidi_override(ch: char) -> bool {
    matches!(
        ch,
        '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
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

/// Replaces the user's home directory prefix in `raw` with `~` when present.
#[must_use]
pub fn replace_home_prefix(raw: &str) -> String {
    kerm_core::config::home_dir()
        .and_then(|home| home.to_str().map(str::to_owned))
        .filter(|home| !home.is_empty())
        .and_then(|home| raw.strip_prefix(&home).map(|rest| format!("~{rest}")))
        .unwrap_or_else(|| raw.to_owned())
}

/// Strips a leading `http://` or `https://` scheme (case-insensitive) from `url`.
#[must_use]
pub fn strip_http_scheme(url: &str) -> &str {
    for prefix in ["https://", "http://"] {
        if let Some((head, rest)) = url.split_at_checked(prefix.len())
            && head.eq_ignore_ascii_case(prefix)
        {
            return rest;
        }
    }
    url
}

/// Formats a filesystem path compactly for UI display: replaces the user's home directory
/// with `~`, strips control/escape sequences, and middle-truncates with `…` to fit `max_chars`.
#[must_use]
pub fn shorten_path_display(raw: &str, max_chars: usize) -> String {
    let home_replaced = replace_home_prefix(raw);
    let sanitized = sanitize_display_text(&home_replaced);
    truncate_middle_chars(&sanitized, max_chars)
}

/// Truncates `text` to at most `max_chars` scalar values, appending `…` when clipped.
#[must_use]
pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    if max_chars == 1 {
        return "…".to_owned();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

/// Middle-truncates `text` with `…` to fit within `max_chars` scalar values (1/3 head, 2/3 tail).
#[must_use]
pub fn truncate_middle_chars(text: &str, max_chars: usize) -> String {
    if max_chars < 5 {
        return truncate_chars(text, max_chars);
    }
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.to_owned();
    }
    let budget = max_chars - 1;
    let tail_len = budget * 2 / 3;
    let head_len = budget - tail_len;
    let head: String = chars[..head_len].iter().collect();
    let tail: String = chars[chars.len() - tail_len..].iter().collect();
    format!("{head}…{tail}")
}

#[cfg(test)]
mod tests {
    use super::{
        current_unix_ms, format_date, format_hhmm, local_today, local_utc_offset_seconds,
        sanitize_display_multiline_text, sanitize_display_text, sanitize_pasted_text,
        shorten_path_display, strip_http_scheme, with_timezone_override,
    };

    #[test]
    fn sanitize_display_text_preserves_diacritics_nbsp_and_zwnj_while_stripping_hazards() {
        let input = "\x1b[31mCafe\u{0301}\x1b[0m\u{00a0}10\u{202f}€ \u{202e}spoof\u{2066}x\u{2069} می\u{200c}خواهم\x1b]0;evil\x07\x00\x7f\u{009b}1m\t\nend";
        assert_eq!(
            sanitize_display_text(input),
            "Cafe\u{0301}\u{00a0}10\u{202f}€ spoofx می\u{200c}خواهم  end"
        );
    }

    #[test]
    fn sanitize_display_multiline_expands_tabs_and_preserves_unicode() {
        assert_eq!(
            sanitize_display_multiline_text(
                "a\tb\r\n\tcafe\u{0301}\u{00a0}می\u{200c}خواهم\u{202e}!"
            ),
            "a   b\n    cafe\u{0301}\u{00a0}می\u{200c}خواهم!"
        );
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
    fn strip_http_scheme_and_shorten_path_display_work() {
        assert_eq!(strip_http_scheme("https://example.com/a"), "example.com/a");
        assert_eq!(strip_http_scheme("HTTP://example.com/a"), "example.com/a");
        assert_eq!(
            strip_http_scheme("ftp://files.example.com"),
            "ftp://files.example.com"
        );

        let long = "/very/long/config/directory/subdir/.env";
        let short = shorten_path_display(long, 20);
        assert_eq!(short.chars().count(), 20);
        assert!(short.contains('…'));
        assert!(short.ends_with("/.env"));
        assert_eq!(shorten_path_display(long, 0), "");
        assert_eq!(shorten_path_display(long, 1), "…");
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

    #[test]
    fn local_utc_offset_seconds_respects_timezone_override() -> Result<(), String> {
        with_timezone_override("UTC", || {
            assert_eq!(local_utc_offset_seconds(), 0);
        })?;
        with_timezone_override("Asia/Tokyo", || {
            assert_eq!(local_utc_offset_seconds(), 9 * 3600);
        })
    }

    #[test]
    fn local_today_matches_zoned_date_under_timezone_override() -> Result<(), String> {
        with_timezone_override("UTC", || {
            let expected = jiff::Timestamp::now()
                .to_zoned(jiff::tz::TimeZone::UTC)
                .date();
            assert_eq!(local_today(), expected);
        })
    }

    #[test]
    fn current_unix_ms_matches_jiff_timestamp_now() {
        let now_ms = current_unix_ms();
        let jiff_ms = u64::try_from(jiff::Timestamp::now().as_millisecond()).unwrap_or(0);
        // 2020-01-01T00:00:00Z in milliseconds.
        assert!(now_ms >= 1_577_836_800_000, "unexpected epoch ms: {now_ms}");
        assert!(
            now_ms.abs_diff(jiff_ms) < 5_000,
            "current_unix_ms ({now_ms}) drifted from jiff::Timestamp::now ({jiff_ms})"
        );
    }
}
