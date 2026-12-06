//! Pusher v7 real-time WebSocket client for Infomaniak kChat.

pub mod backoff;
pub mod error;
pub mod event;
pub mod protocol;
pub mod session;

pub use backoff::ReconnectBackoff;
pub use error::RealtimeError;
pub use event::{ConnectionState, EventScope, RealtimeEvent, classify_event_scope};
pub use protocol::{WorkspaceSubscription, build_pusher_url, presence_channel_name};
pub use session::{PusherConfig, RealtimeCommand, run_session};
