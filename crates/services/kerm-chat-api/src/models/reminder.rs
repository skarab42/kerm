//! Message reminder and cloud limit models for Infomaniak kChat API endpoints.

use serde::{Deserialize, Serialize, Serializer};
use uuid::Uuid;

use crate::quirks::{null_or_default, optional_non_negative_u32, optional_php_bool};

/// Preset reminder delay options accepted by kChat `POST /api/v4/users/me/posts/{post_id}/reminder`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReminderPreset {
    /// Remind in 30 minutes (`"30 minutes"`).
    Minutes30,
    /// Remind in 1 hour (`"1 hour"`).
    Hours1,
    /// Remind in 2 hours (`"2 hours"`).
    Hours2,
    /// Remind tomorrow (`"tomorrow"`).
    Tomorrow,
    /// Remind next Monday (`"monday"`).
    Monday,
}

impl ReminderPreset {
    /// All supported reminder presets in picker display order.
    pub const ALL: [Self; 5] = [
        Self::Minutes30,
        Self::Hours1,
        Self::Hours2,
        Self::Tomorrow,
        Self::Monday,
    ];

    const WIRE_STRS: [&'static str; 5] = ["30 minutes", "1 hour", "2 hours", "tomorrow", "monday"];

    /// Returns the exact wire string expected by kChat for this preset.
    #[must_use]
    pub const fn as_wire_str(self) -> &'static str {
        Self::WIRE_STRS[self as usize]
    }
}

/// Target delivery time for a post reminder (`target_time` field).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReminderTarget {
    /// Server-resolved preset string (e.g. `"30 minutes"`, `"tomorrow"`).
    Preset(ReminderPreset),
    /// Explicit reminder timestamp in Unix seconds (serialized as a JSON integer).
    CustomUnixSecs(i64),
}

impl Serialize for ReminderTarget {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match *self {
            Self::Preset(preset) => serializer.serialize_str(preset.as_wire_str()),
            Self::CustomUnixSecs(secs) => serializer.serialize_i64(secs),
        }
    }
}

/// Request payload for `POST /api/v4/users/me/posts/{post_id}/reminder`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SetPostReminderRequest {
    /// Target reminder time: either a preset string or a Unix timestamp in seconds.
    pub target_time: ReminderTarget,
}

/// Active post reminder returned by `GET /api/v4/users/me/reminders`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PostReminder {
    /// Reminder UUID.
    pub id: Uuid,
    /// Target post UUID.
    pub post_id: Uuid,
    /// Team-scoped user UUID owning the reminder.
    pub team_user_id: Uuid,
    /// Planned delivery timestamp string (RFC 3339 / ISO-8601).
    #[serde(default, deserialize_with = "null_or_default")]
    pub planned_at: String,
}

/// Workspace cloud plan feature limits returned by `GET /api/v4/cloud/limits`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct CloudLimits {
    /// Whether custom date/time reminders are enabled on the current workspace plan.
    #[serde(default, deserialize_with = "optional_php_bool")]
    pub reminder_custom_date: Option<bool>,
    /// Maximum number of custom sidebar categories allowed by the workspace plan (`None` = unlimited/unknown).
    #[serde(default, deserialize_with = "optional_non_negative_u32")]
    pub sidebar_categories: Option<u32>,
}
