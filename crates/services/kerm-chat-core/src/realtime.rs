//! Pusher v7 real-time payload decoding and post-disconnect resynchronization state machine.

mod preferences;

use kerm_chat_api::models::post::{EPHEMERAL_POST_TYPE, Post, PostAcknowledgement, Reaction};
use kerm_chat_rt::{
    EVENT_CUSTOM_STATUS_CHANGED, EVENT_PREFERENCE_CHANGED, EVENT_PREFERENCES_CHANGED,
    EVENT_PREFERENCES_DELETED, EVENT_SCHEDULED_POST_CREATED, EVENT_SCHEDULED_POST_DELETED,
    EVENT_SCHEDULED_POST_UPDATED, EVENT_THREAD_FOLLOW_CHANGED, EVENT_THREAD_READ_CHANGED,
    EVENT_USER_UPDATED, PRESENCE_CHANNEL_PREFIX,
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use tracing::debug;
use uuid::Uuid;

pub use self::preferences::{
    ConversationVisibilityUpdate, extract_collapse_previews_event,
    extract_conversation_visibility_events, extract_show_unread_section_event,
};

/// Clock-skew safety window (5 seconds) subtracted when querying `deleted_posts?since=...` after a
/// disconnect or lagged real-time consumer.
pub const DELETED_POSTS_SKEW_MS: u64 = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SyncPhase {
    #[default]
    Synced,
    PendingInitialCatchup,
    PendingReconnectResync,
}

/// Synchronization state between initial HTTP snapshots and the Pusher real-time stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RealtimeSyncState {
    phase: SyncPhase,
    last_sync_at_ms: Option<u64>,
    disconnected_at_ms: Option<u64>,
}

impl RealtimeSyncState {
    /// Creates a synced state with no recorded watermark.
    #[must_use]
    pub const fn synced() -> Self {
        Self {
            phase: SyncPhase::Synced,
            last_sync_at_ms: None,
            disconnected_at_ms: None,
        }
    }

    /// Creates a state awaiting the first workspace subscription catch-up, anchored at `now_ms`.
    #[must_use]
    pub const fn pending_initial_catchup(now_ms: u64) -> Self {
        Self {
            phase: SyncPhase::PendingInitialCatchup,
            last_sync_at_ms: Some(now_ms),
            disconnected_at_ms: None,
        }
    }

    /// Returns `true` when no initial catch-up or reconnect resync is pending.
    #[must_use]
    pub const fn is_synced(&self) -> bool {
        matches!(self.phase, SyncPhase::Synced)
    }

    /// Returns `true` while waiting for the first workspace subscription catch-up.
    #[must_use]
    pub const fn is_pending_initial_catchup(&self) -> bool {
        matches!(self.phase, SyncPhase::PendingInitialCatchup)
    }

    /// Returns `true` while reconnecting and awaiting a post-disconnect resync.
    #[must_use]
    pub const fn is_pending_reconnect_resync(&self) -> bool {
        matches!(self.phase, SyncPhase::PendingReconnectResync)
    }

    /// Returns the last recorded synchronization timestamp in Unix milliseconds, if any.
    #[must_use]
    pub const fn last_sync_at_ms(&self) -> Option<u64> {
        self.last_sync_at_ms
    }

    /// Returns the timestamp when the current disconnect began in Unix milliseconds, if any.
    #[must_use]
    pub const fn disconnected_at_ms(&self) -> Option<u64> {
        self.disconnected_at_ms
    }

    /// Anchors `last_sync_at_ms` to `now_ms` (e.g., on workspace load or channel open).
    pub const fn record_synced(&mut self, now_ms: u64) {
        self.last_sync_at_ms = Some(now_ms);
    }

    /// Handles a Pusher `Subscribed` event for `channel`.
    ///
    /// Returns `true` when the first workspace subscription in this generation completed and the
    /// caller should run an initial active-channel catch-up refresh.
    pub fn on_subscribed(&mut self, channel: &str, now_ms: u64) -> bool {
        if self.phase != SyncPhase::PendingInitialCatchup
            || !is_workspace_subscription_channel(channel)
        {
            return false;
        }
        self.phase = SyncPhase::Synced;
        self.last_sync_at_ms = Some(now_ms);
        true
    }

    /// Marks that the real-time connection entered `Reconnecting` and requires a full resync on
    /// the next `Connected` transition.
    ///
    /// Preserves the original disconnect timestamp across repeated reconnect attempts so earlier
    /// deletions are never skipped.
    pub const fn on_reconnecting(&mut self, now_ms: u64) {
        self.phase = SyncPhase::PendingReconnectResync;
        if self.disconnected_at_ms.is_none() {
            self.disconnected_at_ms = Some(now_ms);
        }
    }

    /// Handles a `Connected` transition.
    ///
    /// Returns `Some(since_ms)` when a post-disconnect resync was pending, where `since_ms` is the
    /// skew-adjusted Unix-millisecond watermark to pass to `deleted_posts?since=...`.
    pub fn on_connected(&mut self, now_ms: u64) -> Option<u64> {
        if !matches!(self.phase, SyncPhase::PendingReconnectResync) {
            return None;
        }
        let since_ms = self
            .disconnected_at_ms
            .or(self.last_sync_at_ms)
            .unwrap_or(now_ms)
            .saturating_sub(DELETED_POSTS_SKEW_MS);
        self.phase = SyncPhase::Synced;
        self.disconnected_at_ms = None;
        self.last_sync_at_ms = Some(now_ms);
        Some(since_ms)
    }

    /// Handles a lagged real-time consumer event and returns the skew-adjusted `since_ms`
    /// watermark for `deleted_posts?since=...`.
    pub fn on_lagged(&mut self, now_ms: u64) -> u64 {
        let since_ms = self
            .last_sync_at_ms
            .unwrap_or(now_ms)
            .saturating_sub(DELETED_POSTS_SKEW_MS);
        self.last_sync_at_ms = Some(now_ms);
        since_ms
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

pub(super) fn extract_event_payload<T: DeserializeOwned>(
    data: &Value,
    key: &str,
    label: &'static str,
) -> Option<T> {
    let value = parse_embedded_json(data, key)?;
    serde_json::from_value::<T>(value)
        .inspect_err(|err| debug!(label, error = %err, "ignoring invalid realtime payload"))
        .ok()
}

/// Decodes a [`Post`] from a Pusher v7 event `data` payload, handling both object and
/// double-encoded JSON string `data.post` forms.
#[must_use]
pub fn extract_event_post(data: &Value) -> Option<Post> {
    extract_event_payload(data, "post", "post")
}

/// Decodes a [`Reaction`] from a Pusher v7 event `data` payload, handling both object and
/// double-encoded JSON string `data.reaction` forms.
#[must_use]
pub fn extract_event_reaction(data: &Value) -> Option<Reaction> {
    extract_event_payload(data, "reaction", "reaction")
}

/// Decodes a [`PostAcknowledgement`] from a Pusher v7 event `data` payload.
///
/// Handles nested object or double-encoded JSON string `data.acknowledgement` and
/// `data.post_acknowledgement`, as well as top-level `{ post_id, user_id, acknowledged_at }`.
#[must_use]
pub fn extract_event_acknowledgement(data: &Value) -> Option<PostAcknowledgement> {
    extract_event_payload(data, "acknowledgement", "acknowledgement")
        .or_else(|| extract_event_payload(data, "post_acknowledgement", "post_acknowledgement"))
        .or_else(|| {
            if !data.is_object() || data.get("post_id").is_none() || data.get("user_id").is_none() {
                return None;
            }
            serde_json::from_value::<PostAcknowledgement>(data.clone())
                .inspect_err(|err| {
                    debug!(error = %err, "ignoring invalid top-level acknowledgement payload");
                })
                .ok()
        })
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
    let post_value = parse_embedded_json(data, "post");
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

fn parse_nested_uuid(data: &Value, obj_key: &str, nested_key: &str) -> Option<Uuid> {
    let nested = parse_embedded_json(data, obj_key)?;
    parse_uuid_field(&nested, nested_key)
}

/// Extracts the target `channel_id` from a Pusher v7 post or channel event payload.
///
/// Checks top-level `data.channel_id` and falls back to nested or double-encoded
/// `data.post.channel_id`, `data.channel.id`, and `data.channelMember.channel_id`.
#[must_use]
pub fn extract_event_channel_id(data: &Value) -> Option<Uuid> {
    parse_uuid_field(data, "channel_id")
        .or_else(|| parse_nested_uuid(data, "post", "channel_id"))
        .or_else(|| parse_nested_uuid(data, "channel", "id"))
        .or_else(|| parse_nested_uuid(data, "channelMember", "channel_id"))
}

/// Extracts the target `user_id` from a Pusher v7 user/status event payload, supporting both
/// top-level `data.user_id` and nested/double-encoded `data.user.id` objects.
#[must_use]
pub fn extract_event_user_id(data: &Value) -> Option<Uuid> {
    parse_uuid_field(data, "user_id").or_else(|| parse_nested_uuid(data, "user", "id"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use uuid::Uuid;

    use super::{
        DELETED_POSTS_SKEW_MS, RealtimeSyncState, extract_deleted_post_target,
        extract_ephemeral_post, extract_event_channel_id, extract_event_post,
        extract_event_reaction, extract_event_user_id, is_preference_event, is_thread_meta_event,
        is_user_profile_event, is_workspace_subscription_channel,
    };

    #[test]
    fn realtime_sync_state_handles_initial_catchup_and_reconnect_resync() {
        let mut sync = RealtimeSyncState::pending_initial_catchup(10_000);
        assert!(sync.is_pending_initial_catchup());
        assert_eq!(sync.last_sync_at_ms(), Some(10_000));

        assert!(!sync.on_subscribed("presence-channel.abc", 11_000));
        assert!(sync.is_pending_initial_catchup());
        assert_eq!(sync.last_sync_at_ms(), Some(10_000));

        assert!(sync.on_subscribed("private-user.123", 12_000));
        assert!(sync.is_synced());
        assert_eq!(sync.last_sync_at_ms(), Some(12_000));
        assert!(!sync.on_subscribed("private-user.123", 13_000));

        assert_eq!(sync.on_connected(14_000), None);
        sync.on_reconnecting(20_000);
        assert!(sync.is_pending_reconnect_resync());
        assert_eq!(sync.disconnected_at_ms(), Some(20_000));

        // Repeated reconnect attempts must preserve the original disconnect timestamp.
        sync.on_reconnecting(25_000);
        sync.on_reconnecting(31_000);
        assert_eq!(sync.disconnected_at_ms(), Some(20_000));

        assert_eq!(
            sync.on_connected(40_000),
            Some(20_000 - DELETED_POSTS_SKEW_MS)
        );
        assert!(sync.is_synced());
        assert_eq!(sync.disconnected_at_ms(), None);
        assert_eq!(sync.last_sync_at_ms(), Some(40_000));
        assert_eq!(sync.on_connected(41_000), None);
    }

    #[test]
    fn realtime_sync_state_handles_lag_and_saturates_skew_at_zero() {
        let mut sync = RealtimeSyncState::synced();
        assert_eq!(sync.on_connected(1_000), None);

        // First lag without prior sync falls back to now_ms and saturates at 0.
        assert_eq!(sync.on_lagged(2_000), 0);
        assert_eq!(sync.last_sync_at_ms(), Some(2_000));

        // Anchor via record_synced and verify subsequent lag uses that watermark minus skew.
        sync.record_synced(50_000);
        assert_eq!(sync.on_lagged(65_000), 50_000 - DELETED_POSTS_SKEW_MS);
        assert_eq!(sync.last_sync_at_ms(), Some(65_000));

        // Reconnect near epoch zero saturates skew subtraction at 0.
        sync.on_reconnecting(3_000);
        assert_eq!(sync.on_connected(9_000), Some(0));
        assert_eq!(sync.last_sync_at_ms(), Some(9_000));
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
    fn decodes_double_encoded_and_object_reaction_payloads() {
        let post_id = Uuid::from_u128(20);
        let user_id = Uuid::from_u128(30);
        let reaction_json = json!({
            "user_id": user_id,
            "post_id": post_id,
            "emoji_name": "rocket",
            "create_at": 1_700_000_000_000_u64
        });

        let double_encoded = json!({ "reaction": reaction_json.to_string() });
        let decoded = extract_event_reaction(&double_encoded);
        assert_eq!(decoded.as_ref().map(|r| r.post_id), Some(post_id));
        assert_eq!(
            decoded.as_ref().map(|r| r.emoji_name.as_str()),
            Some("rocket")
        );

        let object_payload = json!({ "reaction": reaction_json });
        let decoded_obj = extract_event_reaction(&object_payload);
        assert_eq!(decoded_obj.as_ref().map(|r| r.user_id), Some(user_id));

        assert!(extract_event_reaction(&json!({ "reaction": "{bad-json" })).is_none());
        assert!(extract_event_reaction(&json!({ "reaction": 42 })).is_none());
        assert!(extract_event_reaction(&json!({})).is_none());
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
    fn extracts_event_channel_id_from_top_level_post_channel_and_member_payloads() {
        let ch = Uuid::from_u128(55);
        assert_eq!(
            extract_event_channel_id(&json!({ "channel_id": ch })),
            Some(ch)
        );
        assert_eq!(
            extract_event_channel_id(&json!({ "post": { "channel_id": ch } })),
            Some(ch)
        );
        assert_eq!(
            extract_event_channel_id(&json!({
                "post": json!({ "channel_id": ch }).to_string()
            })),
            Some(ch)
        );
        assert_eq!(
            extract_event_channel_id(&json!({ "channel": { "id": ch, "name": "ops" } })),
            Some(ch)
        );
        assert_eq!(
            extract_event_channel_id(&json!({
                "channel": json!({ "id": ch, "name": "ops" }).to_string()
            })),
            Some(ch)
        );
        assert_eq!(
            extract_event_channel_id(&json!({
                "channelMember": { "channel_id": ch, "roles": "channel_user" }
            })),
            Some(ch)
        );
        assert_eq!(
            extract_event_channel_id(&json!({
                "channelMember": json!({ "channel_id": ch, "roles": "channel_user" }).to_string()
            })),
            Some(ch)
        );
        assert_eq!(
            extract_event_channel_id(&json!({ "channel": "{bad" })),
            None
        );
        assert_eq!(
            extract_event_channel_id(&json!({ "channelMember": "{bad" })),
            None
        );
        assert_eq!(extract_event_channel_id(&json!({})), None);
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

    #[test]
    fn extracts_show_unread_section_from_preference_events() {
        let uid = Uuid::from_u128(1);
        let pref = |cat: &str, name: &str, val: &str| json!({ "user_id": uid, "category": cat, "name": name, "value": val });
        let on = pref("sidebar_settings", "show_unread_section", "true");
        let off = pref("sidebar_settings", "show_unread_section", "false");
        let other = pref("flagged_post", "post-1", "true");
        let cases = [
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
        ];
        for (event, payload, expected) in cases {
            assert_eq!(
                super::extract_show_unread_section_event(event, &payload),
                expected
            );
        }
    }

    #[test]
    fn decodes_acknowledgement_payloads_from_nested_double_encoded_and_top_level() {
        let post_id = Uuid::from_u128(20);
        let user_id = Uuid::from_u128(30);
        let ack_json = json!({
            "user_id": user_id,
            "post_id": post_id,
            "acknowledged_at": 1_700_000_000_000_u64
        });

        for payload in [
            json!({ "acknowledgement": ack_json }),
            json!({ "acknowledgement": ack_json.to_string() }),
            json!({ "post_acknowledgement": ack_json }),
            json!({ "post_acknowledgement": ack_json.to_string() }),
            ack_json,
        ] {
            let decoded = super::extract_event_acknowledgement(&payload);
            assert_eq!(decoded.as_ref().map(|a| a.post_id), Some(post_id));
            assert_eq!(decoded.as_ref().map(|a| a.user_id), Some(user_id));
            assert_eq!(
                decoded.as_ref().map(|a| a.acknowledged_at),
                Some(1_700_000_000_000)
            );
        }

        assert!(
            super::extract_event_acknowledgement(&json!({ "acknowledgement": "{bad" })).is_none()
        );
        assert!(super::extract_event_acknowledgement(&json!({ "post_id": post_id })).is_none());
        assert!(super::extract_event_acknowledgement(&json!({})).is_none());
    }
}
