//! Headless message-reminder domain model, timestamp parsing, and sorting helpers.

use jiff::{Timestamp, Zoned};
use kerm_chat_api::models::{post::Post, reminder::PostReminder};
use tracing::debug;
use uuid::Uuid;

use crate::scheduled::{ScheduleTimeParseError, parse_schedule_time};

/// Hydrated reminder entry ready for display or action dispatch.
#[derive(Debug, Clone)]
pub struct ReminderEntry {
    /// Reminder UUID.
    pub id: Uuid,
    /// Target post UUID.
    pub post_id: Uuid,
    /// Parsed planned delivery timestamp in Unix milliseconds, or `None` if unparseable.
    pub planned_at_ms: Option<i64>,
    /// Raw `planned_at` timestamp string returned by kChat.
    pub planned_at_raw: String,
    /// Hydrated target post, or `None` if deleted/inaccessible.
    pub post: Option<Post>,
}

impl ReminderEntry {
    /// Builds a [`ReminderEntry`] from an API [`PostReminder`] and an optional hydrated [`Post`].
    #[must_use]
    pub fn from_api(reminder: PostReminder, post: Option<Post>) -> Self {
        let planned_at_ms = parse_planned_at_ms(&reminder.planned_at);
        Self {
            id: reminder.id,
            post_id: reminder.post_id,
            planned_at_ms,
            planned_at_raw: reminder.planned_at,
            post,
        }
    }
}

/// Parses an RFC 3339 / ISO-8601 `planned_at` timestamp string into Unix milliseconds.
///
/// Logs a `tracing::debug!` diagnostic and returns `None` if `raw` cannot be parsed.
#[must_use]
pub fn parse_planned_at_ms(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        debug!("reminder planned_at timestamp is empty");
        return None;
    }
    match trimmed.parse::<Timestamp>() {
        Ok(ts) => Some(ts.as_millisecond()),
        Err(err) => {
            debug!(raw = trimmed, error = %err, "failed to parse reminder planned_at timestamp");
            None
        }
    }
}

/// Sorts reminders ascending by `planned_at_ms` (`Some` before `None`), tie-breaking by
/// `planned_at_raw` and then `id`.
pub fn sort_reminders(entries: &mut [ReminderEntry]) {
    entries.sort_by(|a, b| {
        (
            a.planned_at_ms.is_none(),
            a.planned_at_ms.unwrap_or(i64::MAX),
        )
            .cmp(&(
                b.planned_at_ms.is_none(),
                b.planned_at_ms.unwrap_or(i64::MAX),
            ))
            .then_with(|| a.planned_at_raw.cmp(&b.planned_at_raw))
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// Parses a user-entered custom reminder time relative to `now` into Unix seconds.
///
/// Reuses [`parse_schedule_time`] for relative offsets, `HH:MM`, `tomorrow HH:MM`, and explicit
/// local date-time expressions, then converts the future Unix millisecond timestamp to Unix
/// seconds (`div_euclid(1_000)`).
///
/// # Errors
///
/// Returns [`ScheduleTimeParseError`] if `input` is invalid or not strictly in the future.
pub fn parse_custom_reminder_secs(input: &str, now: &Zoned) -> Result<i64, ScheduleTimeParseError> {
    let ms = parse_schedule_time(input, now)?;
    let ms_i64 = i64::try_from(ms).map_err(|_| ScheduleTimeParseError::InvalidFormat)?;
    Ok(ms_i64.div_euclid(1_000))
}

/// Parses a user-entered custom reminder time relative to the current local time into Unix
/// seconds.
///
/// # Errors
///
/// Returns [`ScheduleTimeParseError`] if `input` is invalid or not strictly in the future.
pub fn parse_custom_reminder_secs_now(input: &str) -> Result<i64, ScheduleTimeParseError> {
    parse_custom_reminder_secs(input, &Zoned::now())
}

#[cfg(test)]
mod tests {
    use jiff::{Timestamp, tz::TimeZone};
    use uuid::Uuid;

    use super::{ReminderEntry, parse_custom_reminder_secs, parse_planned_at_ms, sort_reminders};
    use crate::scheduled::ScheduleTimeParseError;

    fn entry(id: u128, planned_at_ms: Option<i64>, planned_at_raw: &str) -> ReminderEntry {
        ReminderEntry {
            id: Uuid::from_u128(id),
            post_id: Uuid::from_u128(id + 100),
            planned_at_ms,
            planned_at_raw: planned_at_raw.to_owned(),
            post: None,
        }
    }

    #[test]
    fn parse_planned_at_ms_parses_rfc3339_offsets_and_rejects_invalid() {
        assert_eq!(
            parse_planned_at_ms("2026-12-20T09:00:00Z"),
            Some(1_797_757_200_000)
        );
        assert_eq!(
            parse_planned_at_ms("  2026-12-20T10:00:00+01:00  "),
            Some(1_797_757_200_000)
        );
        assert_eq!(parse_planned_at_ms(""), None);
        assert_eq!(parse_planned_at_ms("not-a-timestamp"), None);
    }

    #[test]
    fn sort_reminders_orders_some_ascending_then_none_with_raw_and_id_tie_breakers() {
        let mut entries = vec![
            entry(4, None, "z-raw"),
            entry(2, Some(2_000), "b"),
            entry(5, None, "a-raw"),
            entry(3, Some(1_000), "b"),
            entry(1, Some(1_000), "a"),
            entry(0, Some(1_000), "a"),
        ];

        sort_reminders(&mut entries);

        let ordered_ids: Vec<Uuid> = entries.into_iter().map(|e| e.id).collect();
        assert_eq!(
            ordered_ids,
            vec![
                Uuid::from_u128(0),
                Uuid::from_u128(1),
                Uuid::from_u128(3),
                Uuid::from_u128(2),
                Uuid::from_u128(5),
                Uuid::from_u128(4),
            ]
        );
    }

    #[test]
    fn parse_custom_reminder_secs_reuses_schedule_parser_and_converts_to_unix_secs()
    -> Result<(), jiff::Error> {
        let now = "2026-12-16T14:00:00Z"
            .parse::<Timestamp>()?
            .to_zoned(TimeZone::UTC);

        assert_eq!(
            parse_custom_reminder_secs("+30m", &now),
            Ok(now.timestamp().as_second() + 1_800)
        );
        assert_eq!(
            parse_custom_reminder_secs("2026-12-16 15:30", &now),
            Ok(now.timestamp().as_second() + 5_400)
        );
        assert_eq!(
            parse_custom_reminder_secs("2026-12-16 13:59", &now),
            Err(ScheduleTimeParseError::InThePast)
        );
        assert_eq!(
            parse_custom_reminder_secs("nonsense", &now),
            Err(ScheduleTimeParseError::InvalidFormat)
        );
        Ok(())
    }
}
