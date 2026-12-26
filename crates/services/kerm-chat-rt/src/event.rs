//! Domain event classification and real-time event stream types.

use serde_json::Value;
use uuid::Uuid;

use crate::{
    RealtimeError,
    protocol::{EVENT_CLIENT_USER_RECORDING, PUSHER_INTERNAL_PREFIX, PUSHER_PREFIX, TypingPayload},
};

/// Coalesced invalidation/update scope matching the Infomaniak kChat Pusher event taxonomy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EventScope {
    /// Post lifecycle, reactions, or thread updates.
    Posts,
    /// Channel, membership, team, or sidebar category updates.
    Channels,
    /// User presence or profile status updates.
    Status,
}

/// Connection lifecycle state emitted by the Pusher session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    /// Opening WebSocket connection and waiting for `pusher:connection_established`.
    Connecting,
    /// Handshake complete and subscriptions active.
    Connected,
    /// Waiting before attempting reconnection.
    Reconnecting {
        /// 1-based reconnection attempt counter.
        attempt: u32,
        /// Delay in seconds before the next attempt.
        delay_secs: u64,
    },
    /// Session stopped cleanly.
    Disconnected,
}

/// Event emitted by [`crate::session::run_session`] to consumers (such as the TUI).
#[derive(Debug, Clone)]
pub enum RealtimeEvent {
    /// Connection state transition.
    Connection(ConnectionState),
    /// Pusher confirmed subscription to `channel`.
    Subscribed {
        /// Subscribed Pusher channel name.
        channel: String,
    },
    /// Classified domain event from kChat.
    Domain {
        /// High-level invalidation scope.
        scope: EventScope,
        /// Normalized lowercase event name (without leading dot).
        event_name: String,
        /// Source Pusher channel name, if provided.
        channel: Option<String>,
        /// Parsed JSON event payload, if provided.
        data: Option<Value>,
    },
    /// Another user is typing in `channel_id` (`client-user_typing`).
    Typing {
        /// Channel UUID where the user is typing.
        channel_id: Uuid,
        /// Optional root post UUID when typing inside a thread (`None` for top-level channel typing).
        parent_id: Option<Uuid>,
        /// Typing user's team-scoped UUID.
        user_id: Uuid,
    },
    /// Another user is recording a voice message in `channel_id` (`client-user_recording`).
    Recording {
        /// Channel UUID where the user is recording.
        channel_id: Uuid,
        /// Optional root post UUID when recording inside a thread (`None` for top-level channel recording).
        parent_id: Option<Uuid>,
        /// Recording user's team-scoped UUID.
        user_id: Uuid,
    },
    /// Consumer fell behind and one or more non-ephemeral events were dropped; consumer should resync.
    Lagged {
        /// Number of dropped non-ephemeral events since the last delivered notification.
        dropped: usize,
    },
    /// Non-fatal protocol or authorization warning.
    Warning(String),
}

/// Normalized Pusher event name for a newly posted message.
pub const EVENT_POSTED: &str = "posted";

/// Normalized Pusher event name for an edited message.
pub const EVENT_POST_EDITED: &str = "post_edited";

/// Normalized Pusher event name for a deleted message.
pub const EVENT_POST_DELETED: &str = "post_deleted";

/// Normalized Pusher event name when a user acknowledges a priority post.
pub const EVENT_POST_ACKNOWLEDGEMENT_ADDED: &str = "post_acknowledgement_added";

/// Normalized Pusher event name when a user removes a post acknowledgement.
pub const EVENT_POST_ACKNOWLEDGEMENT_REMOVED: &str = "post_acknowledgement_removed";

/// Normalized Pusher event name when an urgent persistent notification fires.
pub const EVENT_PERSISTENT_NOTIFICATION_TRIGGERED: &str = "persistent_notification_triggered";

/// Normalized Pusher event name for an ephemeral (only-visible-to-you) message.
pub const EVENT_EPHEMERAL_MESSAGE: &str = "ephemeral_message";

/// Normalized Pusher event name for thread read-state updates.
pub const EVENT_THREAD_READ_CHANGED: &str = "thread_read_changed";

/// Normalized Pusher event name for thread follow-state updates.
pub const EVENT_THREAD_FOLLOW_CHANGED: &str = "thread_follow_changed";

/// Normalized Pusher event name for thread summary updates.
pub const EVENT_THREAD_UPDATED: &str = "thread_updated";

/// Normalized Pusher event name for scheduled post creation.
pub const EVENT_SCHEDULED_POST_CREATED: &str = "scheduled_post_created";

/// Normalized Pusher event name for scheduled post updates.
pub const EVENT_SCHEDULED_POST_UPDATED: &str = "scheduled_post_updated";

/// Normalized Pusher event name for scheduled post deletion.
pub const EVENT_SCHEDULED_POST_DELETED: &str = "scheduled_post_deleted";

/// Normalized Pusher event name for a restored (unarchived) channel.
pub const EVENT_CHANNEL_RESTORED: &str = "channel_restored";

/// Normalized Pusher event name for channel metadata updates.
pub const EVENT_CHANNEL_UPDATED: &str = "channel_updated";

/// Normalized Pusher event name for channel membership updates.
pub const EVENT_CHANNEL_MEMBER_UPDATED: &str = "channel_member_updated";

/// Normalized Pusher event name when a user is added to a channel.
pub const EVENT_USER_ADDED: &str = "user_added";

/// Normalized Pusher event name when a user is removed from a channel.
pub const EVENT_USER_REMOVED: &str = "user_removed";

/// Normalized Pusher event name when a user group is added to a channel.
pub const EVENT_CHANNEL_GROUP_ADDED: &str = "channel_group_added";

/// Normalized Pusher event name when a user group is removed from a channel.
pub const EVENT_CHANNEL_GROUP_REMOVED: &str = "channel_group_removed";

/// Normalized Pusher event name for a newly added workspace custom emoji.
pub const EVENT_EMOJI_ADDED: &str = "emoji_added";

/// Normalized Pusher event name for a single user preference change.
pub const EVENT_PREFERENCE_CHANGED: &str = "preference_changed";

/// Normalized Pusher event name for batch user preference changes.
pub const EVENT_PREFERENCES_CHANGED: &str = "preferences_changed";

/// Normalized Pusher event name for deleted user preferences.
pub const EVENT_PREFERENCES_DELETED: &str = "preferences_deleted";

/// Normalized Pusher event name for a user presence status change.
pub const EVENT_STATUS_CHANGE: &str = "status_change";

/// Normalized Pusher event name for a user profile update.
pub const EVENT_USER_UPDATED: &str = "user_updated";

/// Normalized Pusher event name for a custom status update.
pub const EVENT_CUSTOM_STATUS_CHANGED: &str = "custom_status_changed";

const POST_EVENTS: &[&str] = &[
    EVENT_POSTED,
    EVENT_POST_EDITED,
    EVENT_POST_DELETED,
    EVENT_POST_ACKNOWLEDGEMENT_ADDED,
    EVENT_POST_ACKNOWLEDGEMENT_REMOVED,
    EVENT_PERSISTENT_NOTIFICATION_TRIGGERED,
    "post_unread",
    EVENT_EPHEMERAL_MESSAGE,
    "reaction_added",
    "reaction_removed",
    EVENT_THREAD_UPDATED,
    EVENT_THREAD_READ_CHANGED,
    EVENT_THREAD_FOLLOW_CHANGED,
    EVENT_SCHEDULED_POST_CREATED,
    EVENT_SCHEDULED_POST_UPDATED,
    EVENT_SCHEDULED_POST_DELETED,
];

const CHANNEL_EVENTS: &[&str] = &[
    "channel_created",
    "channel_deleted",
    EVENT_CHANNEL_RESTORED,
    EVENT_CHANNEL_UPDATED,
    "channel_converted",
    "channel_viewed",
    "multiple_channels_viewed",
    EVENT_CHANNEL_MEMBER_UPDATED,
    "channel_scheme_updated",
    EVENT_CHANNEL_GROUP_ADDED,
    EVENT_CHANNEL_GROUP_REMOVED,
    "direct_added",
    "group_added",
    "new_user",
    EVENT_USER_ADDED,
    EVENT_USER_REMOVED,
    "added_to_team",
    "leave_team",
    "update_team",
    "delete_team",
    "sidebar_category_created",
    "sidebar_category_updated",
    "sidebar_category_deleted",
    "sidebar_category_order_updated",
    EVENT_EMOJI_ADDED,
    EVENT_PREFERENCE_CHANGED,
    EVENT_PREFERENCES_CHANGED,
    EVENT_PREFERENCES_DELETED,
];

const STATUS_EVENTS: &[&str] = &[
    EVENT_STATUS_CHANGE,
    EVENT_USER_UPDATED,
    EVENT_CUSTOM_STATUS_CHANGED,
];

/// Normalizes a Pusher event name (strips optional leading `.` and lowercases).
#[must_use]
pub fn normalize_event_name(raw: &str) -> String {
    let trimmed = raw.trim();
    trimmed
        .strip_prefix('.')
        .unwrap_or(trimmed)
        .to_ascii_lowercase()
}

/// Classifies an upstream kChat Pusher event name into an [`EventScope`].
///
/// Returns `None` for empty names, internal `pusher:*` / `pusher_internal:*` control frames,
/// or unrecognized event names.
#[must_use]
pub fn classify_event_scope(raw_event_name: &str) -> Option<EventScope> {
    let trimmed = raw_event_name.trim();
    if trimmed.is_empty()
        || trimmed.starts_with(PUSHER_PREFIX)
        || trimmed.starts_with(PUSHER_INTERNAL_PREFIX)
    {
        return None;
    }

    let normalized = normalize_event_name(trimmed);
    if POST_EVENTS.contains(&normalized.as_str()) {
        Some(EventScope::Posts)
    } else if CHANNEL_EVENTS.contains(&normalized.as_str()) {
        Some(EventScope::Channels)
    } else if STATUS_EVENTS.contains(&normalized.as_str()) {
        Some(EventScope::Status)
    } else {
        None
    }
}

/// Converts a classified [`crate::protocol::IncomingFrame`] into a [`RealtimeEvent::Domain`].
pub(crate) fn domain_event_from_frame(
    frame: &crate::protocol::IncomingFrame,
) -> Option<RealtimeEvent> {
    let scope = classify_event_scope(&frame.event)?;
    Some(RealtimeEvent::Domain {
        scope,
        event_name: normalize_event_name(&frame.event),
        channel: frame.channel.clone(),
        data: frame.parsed_data_value(),
    })
}

/// Decodes a `client-user_typing` or `client-user_recording` frame into its [`RealtimeEvent`].
pub(crate) fn presence_event_from_frame(
    frame: &crate::protocol::IncomingFrame,
) -> Result<RealtimeEvent, RealtimeError> {
    let TypingPayload {
        channel_id,
        parent_id,
        user_id,
    } = TypingPayload::from_frame(frame)?;
    if frame.event == EVENT_CLIENT_USER_RECORDING {
        Ok(RealtimeEvent::Recording {
            channel_id,
            parent_id,
            user_id,
        })
    } else {
        Ok(RealtimeEvent::Typing {
            channel_id,
            parent_id,
            user_id,
        })
    }
}
