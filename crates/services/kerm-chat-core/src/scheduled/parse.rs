//! Human-friendly schedule time and `/schedule` command argument parsing.

use jiff::{Span, Zoned, civil::Date};
use thiserror::Error;

use super::{local_date_time, zoned_to_unix_ms};

/// Error returned when parsing a user-supplied schedule timestamp expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ScheduleTimeParseError {
    /// Input does not match any supported relative, time-only, or date-time format.
    #[error("invalid schedule time format")]
    InvalidFormat,
    /// Parsed timestamp is not strictly in the future relative to `now`.
    #[error("scheduled time must be in the future")]
    InThePast,
}

/// Parsed argument structure for `/schedule [when] [message]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScheduleCommandArg {
    /// No argument supplied (`/schedule`).
    Empty,
    /// Only a valid future timestamp was supplied (`/schedule +30m`, `/schedule 2026-12-20 09:00`).
    TimeOnly {
        /// Target delivery timestamp in Unix milliseconds.
        scheduled_at_ms: u64,
    },
    /// Both a valid future timestamp and a message body were supplied.
    TimeAndMessage {
        /// Target delivery timestamp in Unix milliseconds.
        scheduled_at_ms: u64,
        /// Trimmed message body to schedule.
        message: String,
    },
}

/// Parses a user-entered schedule time string relative to the current local time.
///
/// # Errors
///
/// Returns [`ScheduleTimeParseError`] if the input is invalid or not in the future.
pub fn parse_schedule_time_now(input: &str) -> Result<u64, ScheduleTimeParseError> {
    parse_schedule_time(input, &Zoned::now())
}

/// Parses the argument tail of `/schedule [when] [message]` relative to the current local time.
///
/// # Errors
///
/// Returns [`ScheduleTimeParseError`] if the leading time expression is invalid or in the past.
pub fn parse_schedule_command_arg_now(
    arg: &str,
) -> Result<ScheduleCommandArg, ScheduleTimeParseError> {
    parse_schedule_command_arg(arg, &Zoned::now())
}

/// Parses a user-entered schedule time string relative to `now`, returning Unix milliseconds.
///
/// Supported formats:
/// - Relative offsets: `+30m`, `+2h`, `+1d`, `in 30m`, `in 2h`, `in 1d`
/// - Time today (or tomorrow if already passed): `HH:MM` (24-hour)
/// - Tomorrow shortcuts: `tomorrow HH:MM`, `demain HH:MM`
/// - Explicit local date & time: `YYYY-MM-DD HH:MM`, `YYYY-MM-DDTHH:MM`
///
/// # Errors
///
/// Returns [`ScheduleTimeParseError::InvalidFormat`] when the syntax or calendar values are
/// invalid, or [`ScheduleTimeParseError::InThePast`] when an explicit date-time is not in the
/// future.
pub fn parse_schedule_time(input: &str, now: &Zoned) -> Result<u64, ScheduleTimeParseError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ScheduleTimeParseError::InvalidFormat);
    }
    if let Some(rel) = trimmed.strip_prefix('+') {
        return parse_relative_offset(rel, now);
    }
    if let Some(rest) = strip_keyword_prefix(trimmed, "in") {
        return parse_relative_offset(rest, now);
    }
    if let Some(rest) = strip_keyword_prefix(trimmed, "tomorrow")
        .or_else(|| strip_keyword_prefix(trimmed, "demain"))
    {
        return parse_tomorrow_time(rest, now);
    }
    if trimmed.contains('-') {
        return parse_explicit_datetime(trimmed, now);
    }
    parse_today_or_tomorrow_time(trimmed, now)
}

/// Parses the argument tail of `/schedule [when] [message]` relative to `now`.
///
/// # Errors
///
/// Returns [`ScheduleTimeParseError`] if the leading time expression is invalid or in the past.
pub fn parse_schedule_command_arg(
    arg: &str,
    now: &Zoned,
) -> Result<ScheduleCommandArg, ScheduleTimeParseError> {
    let trimmed = arg.trim();
    if trimmed.is_empty() {
        return Ok(ScheduleCommandArg::Empty);
    }
    let (time_part, rest) = split_schedule_time_prefix(trimmed);
    let scheduled_at_ms = parse_schedule_time(time_part, now)?;
    let message = rest.trim();
    if message.is_empty() {
        Ok(ScheduleCommandArg::TimeOnly { scheduled_at_ms })
    } else {
        Ok(ScheduleCommandArg::TimeAndMessage {
            scheduled_at_ms,
            message: message.to_owned(),
        })
    }
}

fn split_schedule_time_prefix(trimmed: &str) -> (&str, &str) {
    let (first, after_first) = split_first_token(trimmed);
    let takes_two_tokens = first.eq_ignore_ascii_case("in")
        || first.eq_ignore_ascii_case("tomorrow")
        || first.eq_ignore_ascii_case("demain")
        || looks_like_iso_date(first);
    if !takes_two_tokens {
        return (first, after_first);
    }
    let after_trimmed = after_first.trim_start();
    if after_trimmed.is_empty() {
        return (trimmed, "");
    }
    let (_second, after_second) = split_first_token(after_trimmed);
    let time_len = trimmed.len().saturating_sub(after_second.len());
    (trimmed[..time_len].trim_end(), after_second)
}

fn split_first_token(input: &str) -> (&str, &str) {
    input
        .find(char::is_whitespace)
        .map_or((input, ""), |idx| (&input[..idx], &input[idx..]))
}

const fn looks_like_iso_date(token: &str) -> bool {
    let bytes = token.as_bytes();
    bytes.len() == 10 && bytes[4] == b'-' && bytes[7] == b'-'
}

fn strip_keyword_prefix<'a>(input: &'a str, keyword: &str) -> Option<&'a str> {
    let head = input.get(..keyword.len())?;
    if !head.eq_ignore_ascii_case(keyword) {
        return None;
    }
    let rest = input.get(keyword.len()..)?;
    rest.chars()
        .next()?
        .is_whitespace()
        .then(|| rest.trim_start())
}

fn parse_relative_offset(raw: &str, now: &Zoned) -> Result<u64, ScheduleTimeParseError> {
    let trimmed = raw.trim();
    let unit = trimmed
        .chars()
        .last()
        .ok_or(ScheduleTimeParseError::InvalidFormat)?;
    let num_str = trimmed[..trimmed.len() - unit.len_utf8()].trim();
    let amount: i64 = num_str
        .parse()
        .map_err(|_| ScheduleTimeParseError::InvalidFormat)?;
    if amount <= 0 {
        return Err(ScheduleTimeParseError::InThePast);
    }
    let span = match unit.to_ascii_lowercase() {
        'm' => Span::new().try_minutes(amount),
        'h' => Span::new().try_hours(amount),
        'd' => Span::new().try_days(amount),
        _ => return Err(ScheduleTimeParseError::InvalidFormat),
    }
    .map_err(|_| ScheduleTimeParseError::InvalidFormat)?;
    let target = now
        .checked_add(span)
        .map_err(|_| ScheduleTimeParseError::InvalidFormat)?;
    zoned_to_unix_ms(&target).ok_or(ScheduleTimeParseError::InvalidFormat)
}

fn parse_today_or_tomorrow_time(raw: &str, now: &Zoned) -> Result<u64, ScheduleTimeParseError> {
    let (hour, minute) = parse_hh_mm(raw)?;
    let today = local_date_time(now, now.date(), hour, minute)
        .ok_or(ScheduleTimeParseError::InvalidFormat)?;
    let target = if today.timestamp() > now.timestamp() {
        today
    } else {
        let tomorrow = now
            .date()
            .tomorrow()
            .map_err(|_| ScheduleTimeParseError::InvalidFormat)?;
        local_date_time(now, tomorrow, hour, minute).ok_or(ScheduleTimeParseError::InvalidFormat)?
    };
    zoned_to_unix_ms(&target).ok_or(ScheduleTimeParseError::InvalidFormat)
}

fn parse_tomorrow_time(raw: &str, now: &Zoned) -> Result<u64, ScheduleTimeParseError> {
    let (hour, minute) = parse_hh_mm(raw)?;
    let tomorrow = now
        .date()
        .tomorrow()
        .map_err(|_| ScheduleTimeParseError::InvalidFormat)?;
    let target = local_date_time(now, tomorrow, hour, minute)
        .ok_or(ScheduleTimeParseError::InvalidFormat)?;
    zoned_to_unix_ms(&target).ok_or(ScheduleTimeParseError::InvalidFormat)
}

fn parse_explicit_datetime(raw: &str, now: &Zoned) -> Result<u64, ScheduleTimeParseError> {
    let (date_str, time_str) = raw
        .split_once([' ', 'T', 't'])
        .ok_or(ScheduleTimeParseError::InvalidFormat)?;
    let date: Date = date_str
        .trim()
        .parse()
        .map_err(|_| ScheduleTimeParseError::InvalidFormat)?;
    let (hour, minute) = parse_hh_mm(time_str.trim())?;
    let target =
        local_date_time(now, date, hour, minute).ok_or(ScheduleTimeParseError::InvalidFormat)?;
    if target.timestamp() <= now.timestamp() {
        return Err(ScheduleTimeParseError::InThePast);
    }
    zoned_to_unix_ms(&target).ok_or(ScheduleTimeParseError::InvalidFormat)
}

fn parse_hh_mm(raw: &str) -> Result<(i8, i8), ScheduleTimeParseError> {
    let (h_str, m_str) = raw
        .trim()
        .split_once(':')
        .ok_or(ScheduleTimeParseError::InvalidFormat)?;
    if !(1..=2).contains(&h_str.len()) || m_str.len() != 2 {
        return Err(ScheduleTimeParseError::InvalidFormat);
    }
    let hour: i8 = h_str
        .parse()
        .map_err(|_| ScheduleTimeParseError::InvalidFormat)?;
    let minute: i8 = m_str
        .parse()
        .map_err(|_| ScheduleTimeParseError::InvalidFormat)?;
    if !(0..=23).contains(&hour) || !(0..=59).contains(&minute) {
        return Err(ScheduleTimeParseError::InvalidFormat);
    }
    Ok((hour, minute))
}
