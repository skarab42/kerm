//! Message text formatting helpers (Unicode emoji shortcodes and local timestamps).

use time::{OffsetDateTime, UtcOffset, macros::format_description};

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
    let offset = UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC);
    Some(utc.to_offset(offset))
}

#[cfg(test)]
mod tests {
    use super::{format_date, format_hhmm, replace_shortcodes};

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
}
