//! Pusher v7 real-time WebSocket client for Infomaniak kChat.

pub mod backoff;
pub mod error;
pub mod event;
pub mod protocol;
pub mod session;

pub use backoff::ReconnectBackoff;
pub use error::RealtimeError;
pub use event::{
    ConnectionState, EVENT_CHANNEL_GROUP_ADDED, EVENT_CHANNEL_GROUP_REMOVED,
    EVENT_CHANNEL_MEMBER_UPDATED, EVENT_CHANNEL_RESTORED, EVENT_CHANNEL_UPDATED,
    EVENT_CUSTOM_STATUS_CHANGED, EVENT_EMOJI_ADDED, EVENT_EPHEMERAL_MESSAGE, EVENT_POST_DELETED,
    EVENT_POST_EDITED, EVENT_POSTED, EVENT_PREFERENCE_CHANGED, EVENT_PREFERENCES_CHANGED,
    EVENT_PREFERENCES_DELETED, EVENT_SCHEDULED_POST_CREATED, EVENT_SCHEDULED_POST_DELETED,
    EVENT_SCHEDULED_POST_UPDATED, EVENT_STATUS_CHANGE, EVENT_THREAD_FOLLOW_CHANGED,
    EVENT_THREAD_READ_CHANGED, EVENT_THREAD_UPDATED, EVENT_USER_ADDED, EVENT_USER_REMOVED,
    EVENT_USER_UPDATED, EventScope, RealtimeEvent, classify_event_scope,
};
pub use protocol::{
    PRESENCE_CHANNEL_PREFIX, WorkspaceSubscription, build_pusher_url, presence_channel_name,
};
pub use session::{PusherConfig, RealtimeCommand, run_session};
