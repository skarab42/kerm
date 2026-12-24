//! Pusher v7 user preference event decoding (e.g. `sidebar_settings / show_unread_section`).

use kerm_chat_api::models::user::UserPreference;
use kerm_chat_rt::EVENT_PREFERENCES_DELETED;
use serde_json::Value;
use tracing::debug;

use super::{extract_event_payload, is_preference_event};
use crate::sidebar::{SHOW_UNREAD_SECTION_PREF, SIDEBAR_SETTINGS_CATEGORY};

/// Extracts an updated `sidebar_settings / show_unread_section` boolean from a Pusher v7
/// `preference_changed`, `preferences_changed`, or `preferences_deleted` event payload.
///
/// Handles both raw JSON objects/arrays and double-encoded JSON string fields (`data.preference`
/// or `data.preferences`). Returns `Some(false)` when `preferences_deleted` removes the preference.
#[must_use]
pub fn extract_show_unread_section_event(event_name: &str, data: &Value) -> Option<bool> {
    if !is_preference_event(event_name) {
        return None;
    }
    let prefs = extract_event_preferences(data);
    let matched = prefs
        .into_iter()
        .rfind(|p| p.category == SIDEBAR_SETTINGS_CATEGORY && p.name == SHOW_UNREAD_SECTION_PREF)?;
    if event_name == EVENT_PREFERENCES_DELETED {
        return Some(false);
    }
    Some(matched.value.trim().eq_ignore_ascii_case("true"))
}

fn extract_event_preferences(data: &Value) -> Vec<UserPreference> {
    if let Some(pref) = extract_event_payload::<UserPreference>(data, "preference", "preference") {
        return vec![pref];
    }
    let Some(field) = data.get("preferences") else {
        return Vec::new();
    };
    let parsed = match field {
        Value::Array(_) => Some(field.clone()),
        Value::String(raw) => serde_json::from_str::<Value>(raw)
            .inspect_err(|err| debug!(error = %err, "ignoring malformed realtime preferences JSON"))
            .ok(),
        _ => None,
    };
    let Some(value) = parsed else {
        return Vec::new();
    };
    serde_json::from_value::<Vec<UserPreference>>(value)
        .inspect_err(|err| debug!(error = %err, "ignoring invalid realtime preferences payload"))
        .unwrap_or_default()
}
