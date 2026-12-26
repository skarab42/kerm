//! Headless scheduled-message store, quick presets, and local time parsing.

pub mod parse;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};

use jiff::{ToSpan, Zoned, civil::Weekday};
use kerm_chat_api::models::{post::PostPriority, scheduled::ScheduledPost};
use serde_json::Value;
use uuid::Uuid;

pub use self::parse::{
    ScheduleCommandArg, ScheduleTimeParseError, parse_schedule_command_arg,
    parse_schedule_command_arg_now, parse_schedule_time, parse_schedule_time_now,
};
use crate::messages::normalize_scoped_priority;

/// Local representation of a server-synced scheduled post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledPostEntry {
    /// Scheduled post UUID.
    pub id: Uuid,
    /// Target channel UUID.
    pub channel_id: Uuid,
    /// Optional root post UUID for thread replies.
    pub root_id: Option<Uuid>,
    /// Markdown message body.
    pub message: String,
    /// Attached file IDs.
    pub file_ids: Vec<String>,
    /// Arbitrary post properties preserved across updates.
    pub props: BTreeMap<String, Value>,
    /// Optional normalized message priority (always `None` for thread replies).
    pub priority: Option<PostPriority>,
    /// Target delivery timestamp in Unix milliseconds.
    pub scheduled_at: u64,
    /// Last modification timestamp in Unix milliseconds.
    pub update_at: u64,
    /// Processing timestamp in Unix milliseconds (`0` while pending).
    pub processed_at: u64,
    /// Non-empty error code when delivery failed on the server.
    pub error_code: String,
}

impl ScheduledPostEntry {
    /// Builds a [`ScheduledPostEntry`] from a server [`ScheduledPost`] payload.
    #[must_use]
    pub fn from_api(post: ScheduledPost) -> Self {
        let priority = normalize_scoped_priority(post.root_id, post.priority);
        Self {
            id: post.id,
            channel_id: post.channel_id,
            root_id: post.root_id,
            message: post.message,
            file_ids: post.file_ids,
            props: post.props,
            priority,
            scheduled_at: post.scheduled_at,
            update_at: post.update_at.max(post.create_at),
            processed_at: post.processed_at,
            error_code: post.error_code,
        }
    }

    /// Returns `true` when the server recorded a delivery error for this scheduled post.
    #[must_use]
    pub fn has_error(&self) -> bool {
        !self.error_code.trim().is_empty()
    }
}

/// Headless store for active and failed scheduled posts in the current workspace.
#[derive(Debug, Default, Clone)]
pub struct ScheduledStore {
    entries: HashMap<Uuid, ScheduledPostEntry>,
}

impl ScheduledStore {
    /// Creates an empty [`ScheduledStore`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears all stored scheduled posts.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Replaces all stored scheduled posts from a server response.
    ///
    /// Deleted posts (`delete_at > 0`) and successfully processed posts (`processed_at > 0`
    /// without an error code) are filtered out. Failed posts (`!error_code.is_empty()`) are
    /// kept visible so the user can reschedule, send now, or delete them.
    pub fn set_from_api(&mut self, posts: Vec<ScheduledPost>) {
        self.entries.clear();
        for post in posts {
            if post.delete_at.is_some_and(|ts| ts > 0) {
                continue;
            }
            if post.processed_at > 0 && post.error_code.trim().is_empty() {
                continue;
            }
            let entry = ScheduledPostEntry::from_api(post);
            self.entries.insert(entry.id, entry);
        }
    }

    /// Inserts or updates a scheduled post entry.
    pub fn upsert(&mut self, entry: ScheduledPostEntry) {
        self.entries.insert(entry.id, entry);
    }

    /// Removes and returns a scheduled post by ID, if present.
    pub fn remove(&mut self, id: Uuid) -> Option<ScheduledPostEntry> {
        self.entries.remove(&id)
    }

    /// Returns a reference to a scheduled post by ID, if present.
    #[must_use]
    pub fn get(&self, id: Uuid) -> Option<&ScheduledPostEntry> {
        self.entries.get(&id)
    }

    /// Returns the number of stored scheduled posts.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when there are no stored scheduled posts.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns all stored scheduled posts sorted ascending by `scheduled_at`, then `id`.
    #[must_use]
    pub fn sorted_entries(&self) -> Vec<ScheduledPostEntry> {
        let mut sorted: Vec<ScheduledPostEntry> = self.entries.values().cloned().collect();
        sorted.sort_by_key(|entry| (entry.scheduled_at, entry.id));
        sorted
    }
}

/// Locale-agnostic preset kinds offered in the schedule time picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulePresetKind {
    /// 30 minutes from now.
    In30Minutes,
    /// 1 hour from now.
    In1Hour,
    /// Today at 18:00 local time (omitted when 18:00 has already passed).
    TodayEvening,
    /// Tomorrow at 09:00 local time.
    TomorrowMorning,
    /// Next Monday at 09:00 local time.
    NextMonday,
}

/// Resolved quick schedule preset with its concrete Unix-millisecond timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchedulePreset {
    /// Preset kind for localized label lookup.
    pub kind: SchedulePresetKind,
    /// Target delivery timestamp in Unix milliseconds.
    pub scheduled_at_ms: u64,
}

/// Computes quick schedule presets relative to the current local wall-clock time.
#[must_use]
pub fn build_schedule_presets_now() -> Vec<SchedulePreset> {
    build_schedule_presets(&Zoned::now())
}

/// Computes the deterministic list of quick schedule presets relative to `now`.
#[must_use]
pub fn build_schedule_presets(now: &Zoned) -> Vec<SchedulePreset> {
    let mut presets = Vec::with_capacity(5);
    if let Some(ms) = add_minutes_ms(now, 30) {
        presets.push(SchedulePreset {
            kind: SchedulePresetKind::In30Minutes,
            scheduled_at_ms: ms,
        });
    }
    if let Some(ms) = add_minutes_ms(now, 60) {
        presets.push(SchedulePreset {
            kind: SchedulePresetKind::In1Hour,
            scheduled_at_ms: ms,
        });
    }
    if let Some(evening) = local_date_time(now, now.date(), 18, 0)
        && evening.timestamp() > now.timestamp()
        && let Some(ms) = zoned_to_unix_ms(&evening)
    {
        presets.push(SchedulePreset {
            kind: SchedulePresetKind::TodayEvening,
            scheduled_at_ms: ms,
        });
    }
    if let Ok(tomorrow) = now.date().tomorrow()
        && let Some(morning) = local_date_time(now, tomorrow, 9, 0)
        && let Some(ms) = zoned_to_unix_ms(&morning)
    {
        presets.push(SchedulePreset {
            kind: SchedulePresetKind::TomorrowMorning,
            scheduled_at_ms: ms,
        });
    }
    if let Some(ms) = next_monday_morning_ms(now) {
        presets.push(SchedulePreset {
            kind: SchedulePresetKind::NextMonday,
            scheduled_at_ms: ms,
        });
    }
    presets
}

fn add_minutes_ms(now: &Zoned, minutes: i64) -> Option<u64> {
    let target = now.checked_add(minutes.minutes()).ok()?;
    zoned_to_unix_ms(&target)
}

fn next_monday_morning_ms(now: &Zoned) -> Option<u64> {
    let days_from_monday = match now.weekday() {
        Weekday::Monday => 0,
        Weekday::Tuesday => 1,
        Weekday::Wednesday => 2,
        Weekday::Thursday => 3,
        Weekday::Friday => 4,
        Weekday::Saturday => 5,
        Weekday::Sunday => 6,
    };
    let offset = 7 - days_from_monday;
    let monday_date = now.date().checked_add(offset.days()).ok()?;
    let monday_9am = local_date_time(now, monday_date, 9, 0)?;
    zoned_to_unix_ms(&monday_9am)
}

pub(crate) fn local_date_time(
    reference: &Zoned,
    date: jiff::civil::Date,
    hour: i8,
    minute: i8,
) -> Option<Zoned> {
    date.at(hour, minute, 0, 0)
        .to_zoned(reference.time_zone().clone())
        .ok()
}

pub(crate) fn zoned_to_unix_ms(zoned: &Zoned) -> Option<u64> {
    u64::try_from(zoned.timestamp().as_millisecond()).ok()
}
