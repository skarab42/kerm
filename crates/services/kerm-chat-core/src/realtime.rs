//! Pusher v7 real-time payload decoding and post-disconnect resynchronization state machine.

use kerm_chat_api::models::post::{EPHEMERAL_POST_TYPE, Post};
use kerm_chat_rt::{
    EVENT_CUSTOM_STATUS_CHANGED, EVENT_PREFERENCE_CHANGED, EVENT_PREFERENCES_CHANGED,
    EVENT_PREFERENCES_DELETED, EVENT_SCHEDULED_POST_CREATED, EVENT_SCHEDULED_POST_DELETED,
    EVENT_SCHEDULED_POST_UPDATED, EVENT_THREAD_FOLLOW_CHANGED, EVENT_THREAD_READ_CHANGED,
    EVENT_USER_UPDATED, PRESENCE_CHANNEL_PREFIX,
};
use serde_json::Value;
use tracing::debug;
use uuid::Uuid;

/// Synchronization state between initial HTTP snapshots and the Pusher real-time stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RealtimeSyncState {
    /// No initial catch-up or post-disconnect resync is pending.
    #[default]
    Synced,
    /// Waiting for the first workspace subscription in this generation to catch up active posts.
    PendingInitialCatchup,
    /// Reconnecting after an interruption; a full resync is required on the next `Connected`.
    PendingReconnectResync,
}

impl RealtimeSyncState {
    /// Handles a Pusher `Subscribed` event for `channel`.
    ///
    /// Returns `true` when the first workspace subscription in this generation completed and the
    /// caller should run an initial active-channel catch-up refresh.
    pub fn on_subscribed(&mut self, channel: &str) -> bool {
        if *self != Self::PendingInitialCatchup || !is_workspace_subscription_channel(channel) {
            return false;
        }
        *self = Self::Synced;
        true
    }

    /// Marks that the real-time connection entered `Reconnecting` and requires a full resync on
    /// the next `Connected` transition.
    pub const fn on_reconnecting(&mut self) {
        *self = Self::PendingReconnectResync;
    }

    /// Handles a `Connected` transition.
    ///
    /// Returns `true` when a post-disconnect resync was pending and the caller should perform a
    /// full workspace/channel/status resync.
    pub const fn on_connected(&mut self) -> bool {
        if matches!(*self, Self::PendingReconnectResync) {
            *self = Self::Synced;
            true
        } else {
            false
        }
    }
}

/// Returns `true` when `channel` is a workspace-scoped Pusher channel (not a per-channel
/// presence typing channel `presence-channel.<id>`).
#[must_use]
pub fn is_workspace_subscription_channel(channel: &str) -> bool {
    !channel.starts_with(PRESENCE_CHANNEL_PREFIX)
}

/// Returns `true` for thread metadata events (`thread_read_changed`, `thread_follow_changed`)
/// that should not trigger an active channel post stream refresh.
#[must_use]
pub fn is_thread_meta_event(event_name: &str) -> bool {
    matches!(
        event_name,
        EVENT_THREAD_READ_CHANGED | EVENT_THREAD_FOLLOW_CHANGED
    )
}

/// Returns `true` for scheduled-post lifecycle events (`scheduled_post_created`,
/// `scheduled_post_updated`, `scheduled_post_deleted`).
#[must_use]
pub fn is_scheduled_post_event(event_name: &str) -> bool {
    matches!(
        event_name,
        EVENT_SCHEDULED_POST_CREATED | EVENT_SCHEDULED_POST_UPDATED | EVENT_SCHEDULED_POST_DELETED
    )
}

/// Returns `true` for user preference events (`preference_changed`, `preferences_changed`,
/// `preferences_deleted`).
#[must_use]
pub fn is_preference_event(event_name: &str) -> bool {
    [
        EVENT_PREFERENCE_CHANGED,
        EVENT_PREFERENCES_CHANGED,
        EVENT_PREFERENCES_DELETED,
    ]
    .contains(&event_name)
}

/// Returns `true` for user profile/custom-status events (`user_updated`,
/// `custom_status_changed`) that require refreshing user profile records rather than only
/// presence statuses.
#[must_use]
pub fn is_user_profile_event(event_name: &str) -> bool {
    matches!(event_name, EVENT_USER_UPDATED | EVENT_CUSTOM_STATUS_CHANGED)
}

fn parse_uuid_field(obj: &Value, key: &str) -> Option<Uuid> {
    let raw = obj.get(key).and_then(Value::as_str)?;
    Uuid::parse_str(raw)
        .inspect_err(|err| debug!(key, error = %err, "ignoring invalid realtime UUID field"))
        .ok()
}

fn parse_embedded_json(data: &Value, key: &str) -> Option<Value> {
    let field = data.get(key)?;
    match field {
        Value::Object(_) => Some(field.clone()),
        Value::String(raw) => serde_json::from_str::<Value>(raw)
            .inspect_err(|err| debug!(key, error = %err, "ignoring malformed realtime JSON string"))
            .ok(),
        _ => None,
    }
}

fn parse_post_json(data: &Value) -> Option<Value> {
    parse_embedded_json(data, "post")
}

/// Decodes a [`Post`] from a Pusher v7 event `data` payload, handling both object and
/// double-encoded JSON string `data.post` forms.
#[must_use]
pub fn extract_event_post(data: &Value) -> Option<Post> {
    let post_value = parse_post_json(data)?;
    serde_json::from_value::<Post>(post_value)
        .inspect_err(|err| debug!(error = %err, "ignoring non-post realtime payload"))
        .ok()
}

fn has_valid_uuid(map: &serde_json::Map<String, Value>, key: &str) -> bool {
    map.get(key)
        .and_then(Value::as_str)
        .is_some_and(|raw| Uuid::parse_str(raw).is_ok())
}

/// Decodes an ephemeral [`Post`] from a Pusher v7 `ephemeral_message` `data` payload, normalizing
/// missing/blank `id`, `user_id`, `create_at`, `message`, and forcing `type` to
/// [`EPHEMERAL_POST_TYPE`].
#[must_use]
pub fn extract_ephemeral_post(data: &Value, fallback_now_ms: u64) -> Option<Post> {
    let Value::Object(mut map) = parse_post_json(data)? else {
        return None;
    };
    if !has_valid_uuid(&map, "id") {
        map.insert("id".to_owned(), Value::String(Uuid::new_v4().to_string()));
    }
    if !has_valid_uuid(&map, "user_id") {
        map.insert("user_id".to_owned(), Value::String(Uuid::nil().to_string()));
    }
    let has_nonzero_create_at = map
        .get("create_at")
        .and_then(Value::as_u64)
        .is_some_and(|ts| ts > 0);
    if !has_nonzero_create_at {
        map.insert("create_at".to_owned(), Value::from(fallback_now_ms));
    }
    if matches!(map.get("message"), None | Some(Value::Null)) {
        map.insert("message".to_owned(), Value::String(String::new()));
    }
    map.insert(
        "type".to_owned(),
        Value::String(EPHEMERAL_POST_TYPE.to_owned()),
    );
    serde_json::from_value::<Post>(Value::Object(map))
        .inspect_err(|err| debug!(error = %err, "ignoring invalid ephemeral_message payload"))
        .ok()
}

/// Extracts `(channel_id, post_id)` from a `post_deleted` Pusher v7 payload, supporting both
/// top-level fields and nested/double-encoded `data.post` objects.
#[must_use]
pub fn extract_deleted_post_target(data: &Value) -> Option<(Uuid, Uuid)> {
    let post_value = parse_post_json(data);
    let channel_id = parse_uuid_field(data, "channel_id").or_else(|| {
        post_value
            .as_ref()
            .and_then(|v| parse_uuid_field(v, "channel_id"))
    })?;
    let post_id = post_value
        .as_ref()
        .and_then(|v| parse_uuid_field(v, "id"))
        .or_else(|| parse_uuid_field(data, "post_id"))?;
    Some((channel_id, post_id))
}

fn extract_nested_uuid(
    data: &Value,
    top_key: &str,
    obj_key: &str,
    nested_key: &str,
) -> Option<Uuid> {
    parse_uuid_field(data, top_key).or_else(|| {
        let nested = parse_embedded_json(data, obj_key)?;
        parse_uuid_field(&nested, nested_key)
    })
}

/// Extracts the target `channel_id` from a Pusher v7 post/channel event payload, falling back to
/// `data.post.channel_id` (including double-encoded JSON strings).
#[must_use]
pub fn extract_event_channel_id(data: &Value) -> Option<Uuid> {
    extract_nested_uuid(data, "channel_id", "post", "channel_id")
}

/// Extracts the target `user_id` from a Pusher v7 user/status event payload, supporting both
/// top-level `data.user_id` and nested/double-encoded `data.user.id` objects.
#[must_use]
pub fn extract_event_user_id(data: &Value) -> Option<Uuid> {
    extract_nested_uuid(data, "user_id", "user", "id")
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use uuid::Uuid;

    use super::{
        RealtimeSyncState, extract_deleted_post_target, extract_ephemeral_post,
        extract_event_channel_id, extract_event_post, extract_event_user_id, is_preference_event,
        is_thread_meta_event, is_user_profile_event, is_workspace_subscription_channel,
    };

    #[test]
    fn realtime_sync_state_handles_initial_catchup_and_reconnect_resync() {
        let mut sync = RealtimeSyncState::PendingInitialCatchup;
        assert!(!sync.on_subscribed("presence-channel.abc"));
        assert_eq!(sync, RealtimeSyncState::PendingInitialCatchup);
        assert!(sync.on_subscribed("private-user.123"));
        assert_eq!(sync, RealtimeSyncState::Synced);
        assert!(!sync.on_subscribed("private-user.123"));

        assert!(!sync.on_connected());
        sync.on_reconnecting();
        assert_eq!(sync, RealtimeSyncState::PendingReconnectResync);
        assert!(sync.on_connected());
        assert_eq!(sync, RealtimeSyncState::Synced);
        assert!(!sync.on_connected());
    }

    #[test]
    fn decodes_double_encoded_and_object_post_payloads() {
        let ch = Uuid::from_u128(10);
        let post_id = Uuid::from_u128(20);
        let user_id = Uuid::from_u128(30);
        let post_json = json!({
            "id": post_id,
            "channel_id": ch,
            "user_id": user_id,
            "message": "hello",
            "create_at": 1_700_000_000_000_u64
        });

        let double_encoded = json!({ "post": post_json.to_string() });
        let decoded = extract_event_post(&double_encoded);
        assert_eq!(decoded.as_ref().map(|p| p.id), Some(post_id));
        assert_eq!(extract_event_channel_id(&double_encoded), Some(ch));

        let object_payload = json!({ "post": post_json });
        assert_eq!(
            extract_event_post(&object_payload).map(|p| p.id),
            Some(post_id)
        );
        assert_eq!(
            extract_deleted_post_target(&double_encoded),
            Some((ch, post_id))
        );

        let top_level_delete = json!({ "channel_id": ch, "post_id": post_id });
        assert_eq!(
            extract_deleted_post_target(&top_level_delete),
            Some((ch, post_id))
        );
        assert_eq!(extract_event_channel_id(&top_level_delete), Some(ch));

        let malformed = json!({ "post": "{not-json" });
        assert!(extract_event_post(&malformed).is_none());
        assert!(extract_event_channel_id(&malformed).is_none());
    }

    #[test]
    fn classifies_workspace_channels_and_thread_meta_events() {
        assert!(is_workspace_subscription_channel("private-user.42"));
        assert!(!is_workspace_subscription_channel("presence-channel.abc"));
        assert!(is_thread_meta_event("thread_read_changed"));
        assert!(is_thread_meta_event("thread_follow_changed"));
        assert!(!is_thread_meta_event("posted"));
    }

    #[test]
    fn extract_ephemeral_post_normalizes_missing_fields_and_attachment_only_posts() {
        let ch = Uuid::from_u128(10);
        let fallback_now = 1_750_000_000_000_u64;

        let double_encoded = json!({
            "post": json!({
                "id": "",
                "channel_id": ch,
                "user_id": "not-a-uuid",
                "message": "Only visible to you",
                "create_at": 0,
                "type": ""
            }).to_string()
        });
        let post = extract_ephemeral_post(&double_encoded, fallback_now);
        assert!(post.is_some());
        if let Some(p) = post {
            assert!(!p.id.is_nil());
            assert_eq!(p.channel_id, ch);
            assert!(p.user_id.is_nil());
            assert_eq!(p.create_at, fallback_now);
            assert_eq!(p.message, "Only visible to you");
            assert!(p.is_ephemeral());
            assert!(!p.is_system());
        }

        let attachment_only = json!({
            "post": {
                "channel_id": ch,
                "props": { "attachments": [{ "title": "Reminder" }] }
            }
        });
        let att_post = extract_ephemeral_post(&attachment_only, fallback_now);
        assert!(att_post.is_some());
        if let Some(p) = att_post {
            assert_eq!(p.message, "");
            assert_eq!(p.message_attachments().len(), 1);
            assert!(p.is_ephemeral());
            assert_eq!(p.create_at, fallback_now);
        }
    }

    #[test]
    fn extract_ephemeral_post_preserves_explicit_ids_and_rejects_invalid_payloads() {
        let ch = Uuid::from_u128(10);
        let explicit_id = Uuid::from_u128(77);
        let explicit_user = Uuid::from_u128(88);
        let fallback_now = 1_750_000_000_000_u64;

        let explicit = json!({
            "post": {
                "id": explicit_id,
                "channel_id": ch,
                "user_id": explicit_user,
                "message": "hello",
                "create_at": 1_700_000_000_123_u64
            }
        });
        let exp_post = extract_ephemeral_post(&explicit, fallback_now);
        assert!(exp_post.is_some());
        if let Some(p) = exp_post {
            assert_eq!(p.id, explicit_id);
            assert_eq!(p.user_id, explicit_user);
            assert_eq!(p.create_at, 1_700_000_000_123_u64);
            assert!(p.is_ephemeral());
        }

        let invalid_channel = json!({
            "post": { "channel_id": "not-a-uuid", "message": "bad" }
        });
        assert!(extract_ephemeral_post(&invalid_channel, fallback_now).is_none());

        let invalid_message = json!({
            "post": { "channel_id": ch, "message": 42 }
        });
        assert!(extract_ephemeral_post(&invalid_message, fallback_now).is_none());
    }

    #[test]
    fn extracts_event_user_id_from_top_level_object_and_double_encoded_user() {
        let uid = Uuid::from_u128(42);
        assert_eq!(extract_event_user_id(&json!({ "user_id": uid })), Some(uid));
        assert_eq!(
            extract_event_user_id(&json!({ "user": { "id": uid, "username": "alice" } })),
            Some(uid)
        );
        assert_eq!(
            extract_event_user_id(&json!({
                "user": json!({ "id": uid, "username": "alice" }).to_string()
            })),
            Some(uid)
        );
        assert_eq!(
            extract_event_user_id(&json!({
                "user_id": 12345,
                "user": { "id": uid }
            })),
            Some(uid)
        );
        assert_eq!(extract_event_user_id(&json!({ "user": "{not-json" })), None);
        assert_eq!(extract_event_user_id(&json!({})), None);
    }

    #[test]
    fn classifies_preference_and_user_profile_events() {
        assert!(is_preference_event("preference_changed"));
        assert!(is_preference_event("preferences_changed"));
        assert!(is_preference_event("preferences_deleted"));
        assert!(!is_preference_event("channel_updated"));

        assert!(is_user_profile_event("user_updated"));
        assert!(is_user_profile_event("custom_status_changed"));
        assert!(!is_user_profile_event("status_change"));
    }
}
