//! Pusher v7 user preference event decoding (e.g. `sidebar_settings / show_unread_section`,
//! `direct_channel_show`, and `group_channel_show`).

use kerm_chat_api::models::user::UserPreference;
use kerm_chat_rt::EVENT_PREFERENCES_DELETED;
use serde_json::Value;
use tracing::debug;

use super::{extract_event_payload, is_preference_event};
pub use crate::sidebar::ConversationVisibilityUpdate;
use crate::{
    messages::{COLLAPSE_PREVIEWS_PREF, DISPLAY_SETTINGS_CATEGORY},
    sidebar::{
        SHOW_UNREAD_SECTION_PREF, SIDEBAR_SETTINGS_CATEGORY, parse_conversation_visibility_pref,
    },
};

const SHOW_UNREAD_KEY: (&str, &str) = (SIDEBAR_SETTINGS_CATEGORY, SHOW_UNREAD_SECTION_PREF);
const COLLAPSE_PREVIEWS_KEY: (&str, &str) = (DISPLAY_SETTINGS_CATEGORY, COLLAPSE_PREVIEWS_PREF);

/// Extracts an updated `sidebar_settings / show_unread_section` boolean from a Pusher v7
/// `preference_changed`, `preferences_changed`, or `preferences_deleted` event payload.
///
/// Handles both raw JSON objects/arrays and double-encoded JSON string fields (`data.preference`
/// or `data.preferences`). Returns `Some(false)` when `preferences_deleted` removes the preference.
#[must_use]
pub fn extract_show_unread_section_event(event_name: &str, data: &Value) -> Option<bool> {
    extract_bool_preference_event(event_name, data, SHOW_UNREAD_KEY)
}

/// Extracts an updated `display_settings / collapse_previews` boolean from a Pusher v7
/// `preference_changed`, `preferences_changed`, or `preferences_deleted` event payload.
///
/// Handles both raw JSON objects/arrays and double-encoded JSON string fields (`data.preference`
/// or `data.preferences`). Returns `Some(false)` when `preferences_deleted` removes the preference.
#[must_use]
pub fn extract_collapse_previews_event(event_name: &str, data: &Value) -> Option<bool> {
    extract_bool_preference_event(event_name, data, COLLAPSE_PREVIEWS_KEY)
}

fn extract_bool_preference_event(
    event_name: &str,
    data: &Value,
    (category, name): (&str, &str),
) -> Option<bool> {
    if !is_preference_event(event_name) {
        return None;
    }
    let prefs = extract_event_preferences(data);
    let matched = prefs
        .into_iter()
        .rfind(|p| p.category == category && p.name == name)?;
    if event_name == EVENT_PREFERENCES_DELETED {
        return Some(false);
    }
    Some(matched.value.trim().eq_ignore_ascii_case("true"))
}

/// Extracts DM/GM sidebar visibility updates (`direct_channel_show` / `group_channel_show`)
/// from a Pusher v7 `preference_changed`, `preferences_changed`, or `preferences_deleted`
/// event payload.
///
/// On `preferences_deleted`, deleted visibility preferences are emitted as `visible: true`
/// because absent preferences default to visible. Invalid UUID preference names are logged at
/// `debug` and ignored.
#[must_use]
pub fn extract_conversation_visibility_events(
    event_name: &str,
    data: &Value,
) -> Vec<ConversationVisibilityUpdate> {
    if !is_preference_event(event_name) {
        return Vec::new();
    }
    let deleted = event_name == EVENT_PREFERENCES_DELETED;
    extract_event_preferences(data)
        .iter()
        .filter_map(parse_conversation_visibility_pref)
        .map(|update| {
            if deleted {
                update.with_visible(true)
            } else {
                update
            }
        })
        .collect()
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

#[cfg(test)]
mod tests {
    use serde_json::json;
    use uuid::Uuid;

    use super::{
        ConversationVisibilityUpdate, extract_collapse_previews_event,
        extract_conversation_visibility_events,
    };

    #[test]
    fn extracts_collapse_previews_from_preference_events() {
        let uid = Uuid::from_u128(1);
        let pref = |cat: &str, name: &str, val: &str| json!({ "user_id": uid, "category": cat, "name": name, "value": val });
        let on = pref("display_settings", "collapse_previews", "true");
        let off = pref("display_settings", "collapse_previews", "false");
        let other = pref("sidebar_settings", "show_unread_section", "true");

        for (event, payload, expected) in [
            (
                "preference_changed",
                json!({ "preference": on.to_string() }),
                Some(true),
            ),
            (
                "preference_changed",
                json!({ "preference": off }),
                Some(false),
            ),
            (
                "preferences_changed",
                json!({ "preferences": json!([other, on]).to_string() }),
                Some(true),
            ),
            (
                "preferences_deleted",
                json!({ "preferences": [on] }),
                Some(false),
            ),
            (
                "preferences_changed",
                json!({ "preferences": [other] }),
                None,
            ),
            ("posted", json!({ "preference": on }), None),
        ] {
            assert_eq!(extract_collapse_previews_event(event, &payload), expected);
        }
    }

    #[test]
    fn extracts_conversation_visibility_from_preference_events() {
        let (uid, peer_id, gm_id) = (Uuid::from_u128(1), Uuid::from_u128(10), Uuid::from_u128(20));
        let pref = |cat: &str, name: &str, val: &str| json!({ "user_id": uid, "category": cat, "name": name, "value": val });
        let dm_hide = pref("direct_channel_show", &peer_id.to_string(), "false");
        let gm_show = pref("group_channel_show", &gm_id.to_string(), "true");
        let gm_hide = pref("group_channel_show", &gm_id.to_string(), "FALSE");
        let invalid = pref("direct_channel_show", "not-a-uuid", "false");
        let other = pref("flagged_post", "post-1", "true");

        let dm_hidden = ConversationVisibilityUpdate::DirectPeer {
            peer_id,
            visible: false,
        };
        let dm_visible = ConversationVisibilityUpdate::DirectPeer {
            peer_id,
            visible: true,
        };
        let gm_visible = ConversationVisibilityUpdate::GroupChannel {
            channel_id: gm_id,
            visible: true,
        };

        assert_eq!(
            extract_conversation_visibility_events(
                "preference_changed",
                &json!({ "preference": dm_hide.to_string() })
            ),
            vec![dm_hidden]
        );
        assert_eq!(
            extract_conversation_visibility_events(
                "preferences_changed",
                &json!({ "preferences": json!([other, invalid, dm_hide, gm_show]).to_string() })
            ),
            vec![dm_hidden, gm_visible]
        );
        assert_eq!(
            extract_conversation_visibility_events(
                "preferences_deleted",
                &json!({ "preferences": [dm_hide, gm_hide] })
            ),
            vec![dm_visible, gm_visible]
        );
        assert_eq!(
            extract_conversation_visibility_events("posted", &json!({ "preference": gm_show })),
            Vec::new()
        );
    }
}
