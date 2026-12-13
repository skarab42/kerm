//! Terminal text sanitization, Unicode-width truncation, and local `HH:MM` timestamp formatting.

use std::cell::RefCell;

use jiff::{Timestamp, Zoned, tz::TimeZone};
use ratatui::text::Span;
use unicode_segmentation::UnicodeSegmentation;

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

/// Formats a filesystem path compactly for TUI display: replaces the user's home directory
/// with `~`, strips terminal control sequences, and middle-truncates with `…` to fit `max_width`.
#[must_use]
pub fn shorten_path_display(raw: &str, max_width: usize) -> String {
    let home_replaced = kerm_core::config::home_dir()
        .and_then(|home| home.to_str().map(str::to_owned))
        .filter(|home| !home.is_empty())
        .and_then(|home| raw.strip_prefix(&home).map(|rest| format!("~{rest}")))
        .unwrap_or_else(|| raw.to_owned());

    let sanitized = sanitize_terminal_text(&home_replaced);
    truncate_middle(&sanitized, max_width)
}

fn truncate_middle(text: &str, max_width: usize) -> String {
    if max_width < 5 {
        return truncate_to_width(text, max_width);
    }
    if Span::raw(text).width() <= max_width {
        return text.to_owned();
    }

    let graphemes: Vec<(&str, usize)> = text
        .graphemes(true)
        .map(|g| (g, Span::raw(g).width()))
        .collect();
    let budget = max_width - 1;
    let tail_budget = budget * 2 / 3;
    let head_budget = budget - tail_budget;

    let head = take_width_prefix(&graphemes, head_budget);
    let tail = take_width_suffix(&graphemes, tail_budget);
    format!("{head}…{tail}")
}

fn take_width_prefix(graphemes: &[(&str, usize)], budget: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for &(g, w) in graphemes {
        if used + w > budget {
            break;
        }
        out.push_str(g);
        used += w;
    }
    out
}

fn take_width_suffix(graphemes: &[(&str, usize)], budget: usize) -> String {
    let mut start = graphemes.len();
    let mut used = 0;
    for (idx, &(_, w)) in graphemes.iter().enumerate().rev() {
        if used + w > budget {
            break;
        }
        start = idx;
        used += w;
    }
    graphemes[start..].iter().map(|&(g, _)| g).collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SanitizeMode {
    Display,
    Paste,
}

fn sanitize_inner(input: &str, allow_newlines: bool, mode: SanitizeMode) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '\x1b' => skip_esc_sequence(&mut chars),
            '\u{009b}' => skip_csi_sequence(&mut chars),
            '\n' if allow_newlines => out.push('\n'),
            '\t' | '\n' | '\r' => out.push(' '),
            c if c.is_control() => {}
            c if mode == SanitizeMode::Display => push_display_char(&mut out, c),
            c => out.push(c),
        }
    }
    out
}

fn push_display_char(out: &mut String, ch: char) {
    if is_unicode_space(ch) {
        out.push(' ');
    } else if ('\u{0300}'..='\u{036f}').contains(&ch) {
        if let Some(prev) = out.pop() {
            out.push(compose_latin_nfd(prev, ch).unwrap_or(prev));
        }
    } else if !is_width_hazard(ch) {
        out.push(ch);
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
    use ratatui::text::Span;

    use super::{
        format_date, format_hhmm, sanitize_pasted_text, sanitize_terminal_text,
        shorten_path_display, truncate_middle, truncate_to_width, with_timezone_override,
    };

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

    #[test]
    fn middle_truncates_long_paths_keeping_start_and_end() {
        let long = r"~\AppData\Roaming\kerm\config\very-long-subdir\.env";
        let short = truncate_middle(long, 30);
        assert_eq!(Span::raw(&short).width(), 30);
        assert!(short.starts_with(r"~\App"));
        assert!(short.ends_with(r"\.env"));
        assert!(short.contains('…'));
    }

    #[test]
    fn shorten_path_display_handles_cjk_wide_chars() {
        let path = "/home/用户/文档/非常长的子目录名称/配置/.env";
        for max_width in [5, 6, 10, 15, 20] {
            let out = shorten_path_display(path, max_width);
            assert!(
                Span::raw(&out).width() <= max_width,
                "width {} exceeded max_width {max_width} for {out:?}",
                Span::raw(&out).width()
            );
            assert!(out.contains('…'));
        }
    }

    #[test]
    fn shorten_path_display_handles_nfd_combining_marks() {
        let path = "/re\u{0301}pertoire/cafe\u{0301}/tre\u{0300}s-long-dossier/.env";
        let out = shorten_path_display(path, 16);
        assert!(Span::raw(&out).width() <= 16);
        assert!(out.contains('…'));
        assert!(out.ends_with("/.env"));

        // Also verify uncomposed combining marks directly in truncate_middle.
        let uncomposed = "α\u{0301}β\u{0301}γ\u{0301}δ\u{0301}ε\u{0301}ζ\u{0301}η\u{0301}";
        let mid = truncate_middle(uncomposed, 5);
        assert!(Span::raw(&mid).width() <= 5);
        assert!(mid.contains('…'));
    }

    #[test]
    fn shorten_path_display_strips_terminal_control_chars() {
        let dirty = "\x1b[31m/tmp/evil\x1b]0;title\x07\x00\n/config/.env\x1b[0m";
        let out = shorten_path_display(dirty, 24);
        assert!(Span::raw(&out).width() <= 24);
        assert!(!out.contains('\x1b'));
        assert!(!out.contains('\x07'));
        assert!(!out.contains('\x00'));
        assert!(!out.contains('\n'));
        assert!(out.ends_with("/.env"));
    }

    #[test]
    fn shorten_path_display_enforces_small_max_widths() {
        let paths = [
            r"~\AppData\Roaming\kerm\.env",
            "/用户/文档/配置/.env",
            "/re\u{0301}pertoire/.env",
        ];
        for path in paths {
            for max_width in 0..5 {
                let out = shorten_path_display(path, max_width);
                assert!(
                    Span::raw(&out).width() <= max_width,
                    "path {path:?} max_width {max_width} produced {out:?} (width {})",
                    Span::raw(&out).width()
                );
            }
        }
        assert_eq!(shorten_path_display("/some/long/path", 0), "");
        assert_eq!(shorten_path_display("/some/long/path", 1), "…");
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
        // Winter vs summer and spring-forward / fall-back midnight boundaries in Europe/Zurich.
        // CET (+01:00) vs CEST (+02:00) changes both HH:MM and calendar date around 22:30 UTC.
        let cases = [
            (1_768_516_200_000, "2026-01-15", "23:30"), // 2026-01-15T22:30:00Z (winter CET)
            (1_784_154_600_000, "2026-07-16", "00:30"), // 2026-07-15T22:30:00Z (summer CEST)
            (1_774_737_000_000, "2026-03-28", "23:30"), // 2026-03-28T22:30:00Z (pre spring-forward)
            (1_774_823_400_000, "2026-03-30", "00:30"), // 2026-03-29T22:30:00Z (post spring-forward)
            (1_792_881_000_000, "2026-10-25", "00:30"), // 2026-10-24T22:30:00Z (pre fall-back)
            (1_792_967_400_000, "2026-10-25", "23:30"), // 2026-10-25T22:30:00Z (post fall-back)
            (i64::MAX, "----/--/--", "--:--"),          // out-of-range fallback
        ];

        with_timezone_override("Europe/Zurich", || {
            for (ts_ms, expected_date, expected_hhmm) in cases {
                assert_eq!(format_date(ts_ms), expected_date, "ts_ms={ts_ms}");
                assert_eq!(format_hhmm(ts_ms), expected_hhmm, "ts_ms={ts_ms}");
            }
        })
    }
}
