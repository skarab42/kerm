//! Pusher v7 real-time payload decoding and post-disconnect resynchronization state machine.

use kerm_chat_api::models::post::Post;
use kerm_chat_rt::{
    EVENT_SCHEDULED_POST_CREATED, EVENT_SCHEDULED_POST_DELETED, EVENT_SCHEDULED_POST_UPDATED,
    EVENT_THREAD_FOLLOW_CHANGED, EVENT_THREAD_READ_CHANGED, PRESENCE_CHANNEL_PREFIX,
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

fn parse_uuid_field(obj: &Value, key: &str) -> Option<Uuid> {
    let raw = obj.get(key).and_then(Value::as_str)?;
    Uuid::parse_str(raw)
        .inspect_err(|err| debug!(key, error = %err, "ignoring invalid realtime UUID field"))
        .ok()
}

fn parse_post_json(data: &Value) -> Option<Value> {
    let post = data.get("post")?;
    match post {
        Value::Object(_) => Some(post.clone()),
        Value::String(raw) => serde_json::from_str::<Value>(raw)
            .inspect_err(|err| debug!(error = %err, "ignoring malformed realtime post string"))
            .ok(),
        _ => None,
    }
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

/// Extracts the target `channel_id` from a Pusher v7 post/channel event payload, falling back to
/// `data.post.channel_id` (including double-encoded JSON strings).
#[must_use]
pub fn extract_event_channel_id(data: &Value) -> Option<Uuid> {
    if let Some(id) = parse_uuid_field(data, "channel_id") {
        return Some(id);
    }
    let post = parse_post_json(data)?;
    parse_uuid_field(&post, "channel_id")
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use uuid::Uuid;

    use super::{
        RealtimeSyncState, extract_deleted_post_target, extract_event_channel_id,
        extract_event_post, is_thread_meta_event, is_workspace_subscription_channel,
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
}
