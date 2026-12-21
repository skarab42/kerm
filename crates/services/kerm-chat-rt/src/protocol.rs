//! Pusher Channels v7 wire framing, URL builder, and channel subscriptions.

use kerm_chat_api::{Subdomain, models::broadcast::BroadcastAuth};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use url::Url;
use uuid::Uuid;

use crate::RealtimeError;

/// Canonical Infomaniak kChat Pusher WebSocket host.
pub const PUSHER_WS_HOST: &str = "websocket.kchat.infomaniak.com";

/// Infomaniak kChat Pusher application key.
pub const PUSHER_APP_KEY: &str = "kchat-key";

/// Pusher wire protocol version spoken by kChat.
pub const PUSHER_PROTOCOL_VERSION: &str = "7";

/// Default Pusher activity timeout (seconds) when the server omits it.
pub const DEFAULT_ACTIVITY_TIMEOUT_SECS: u64 = 120;

/// Pusher control-frame event prefix.
pub(crate) const PUSHER_PREFIX: &str = "pusher:";

/// Pusher internal control-frame event prefix.
pub(crate) const PUSHER_INTERNAL_PREFIX: &str = "pusher_internal:";

/// Pusher handshake established event name.
pub(crate) const EVENT_CONNECTION_ESTABLISHED: &str = "pusher:connection_established";

/// Pusher heartbeat ping event name.
pub(crate) const EVENT_PING: &str = "pusher:ping";

/// Pusher heartbeat pong event name.
pub(crate) const EVENT_PONG: &str = "pusher:pong";

/// Pusher channel subscribe event name.
pub(crate) const EVENT_SUBSCRIBE: &str = "pusher:subscribe";

/// Pusher channel unsubscribe event name.
pub(crate) const EVENT_UNSUBSCRIBE: &str = "pusher:unsubscribe";

/// Pusher internal subscription confirmation event name.
pub(crate) const EVENT_SUBSCRIPTION_SUCCEEDED: &str = "pusher_internal:subscription_succeeded";

/// Pusher subscription error event name.
pub(crate) const EVENT_SUBSCRIPTION_ERROR: &str = "pusher:subscription_error";

/// Pusher server error event name.
pub(crate) const EVENT_ERROR: &str = "pusher:error";

/// kChat presence client typing event name.
pub(crate) const EVENT_CLIENT_USER_TYPING: &str = "client-user_typing";

/// kChat presence client voice-recording event name.
pub(crate) const EVENT_CLIENT_USER_RECORDING: &str = "client-user_recording";

/// Workspace identity used to subscribe to kChat private and presence Pusher channels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceSubscription {
    /// Validated workspace subdomain used for `POST /broadcasting/auth`.
    pub subdomain: Subdomain,
    /// Workspace team UUID (`private-team.<team_id>`).
    pub team_id: Uuid,
    /// Team-scoped user UUID (`presence-teamUser.<team_user_id>`).
    pub team_user_id: Uuid,
    /// Numeric Infomaniak account user ID (`presence-user.<ik_user_id>`).
    pub ik_user_id: u64,
}

impl WorkspaceSubscription {
    /// Returns the three canonical Pusher channel names for this workspace.
    #[must_use]
    pub fn channel_names(&self) -> [String; 3] {
        [
            format!("private-team.{}", self.team_id),
            format!("presence-teamUser.{}", self.team_user_id),
            format!("presence-user.{}", self.ik_user_id),
        ]
    }
}

/// Pusher channel prefix for per-channel presence typing subscriptions (`presence-channel.<id>`).
pub const PRESENCE_CHANNEL_PREFIX: &str = "presence-channel.";

/// Returns the canonical Pusher presence channel name for a kChat channel (`presence-channel.<id>`).
#[must_use]
pub fn presence_channel_name(channel_id: Uuid) -> String {
    format!("{PRESENCE_CHANNEL_PREFIX}{channel_id}")
}

/// Payload of a `client-user_typing` Pusher client event.
///
/// kChat's web client wraps presence client events in
/// `{ action, seq, data: { channel_id, parent_id, user_id } }`.
/// [`TypingPayload::from_frame`] accepts both the wrapped envelope and a flat object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct TypingPayload {
    /// Target channel UUID.
    pub channel_id: Uuid,
    /// Optional root post UUID when typing inside a thread (`None` for top-level channel typing).
    #[serde(default, deserialize_with = "kerm_chat_api::quirks::optional_uuid")]
    pub parent_id: Option<Uuid>,
    /// Typing user's team-scoped UUID.
    pub user_id: Uuid,
}

impl TypingPayload {
    /// Decodes a `client-user_typing` payload from an [`IncomingFrame`], supporting both
    /// kChat's `{ action, seq, data: { channel_id, user_id } }` wrapper and flat payloads.
    ///
    /// # Errors
    ///
    /// Returns [`RealtimeError`] if the frame `data` is missing or malformed.
    pub fn from_frame(frame: &IncomingFrame) -> Result<Self, RealtimeError> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum WireTyping {
            Wrapped { data: TypingPayload },
            Flat(TypingPayload),
        }

        match frame.decode_data::<WireTyping>()? {
            WireTyping::Wrapped { data } | WireTyping::Flat(data) => Ok(data),
        }
    }
}

/// Builds the canonical Pusher v7 WebSocket connection URL (or uses an override for tests).
///
/// # Errors
///
/// Returns [`RealtimeError::InvalidUrl`] if URL parsing fails.
pub fn build_pusher_url(override_url: Option<&Url>) -> Result<Url, RealtimeError> {
    if let Some(url) = override_url {
        return Ok(url.clone());
    }

    let mut url = Url::parse(&format!("wss://{PUSHER_WS_HOST}/app/{PUSHER_APP_KEY}"))?;
    url.query_pairs_mut()
        .append_pair("protocol", PUSHER_PROTOCOL_VERSION)
        .append_pair("client", "kerm-chat")
        .append_pair("version", env!("CARGO_PKG_VERSION"))
        .append_pair("flash", "false");
    Ok(url)
}

/// Incoming Pusher v7 JSON envelope.
#[derive(Debug, Clone, Deserialize)]
pub struct IncomingFrame {
    /// Pusher or domain event name.
    pub event: String,
    /// Optional channel name on which the event was broadcast.
    #[serde(default)]
    pub channel: Option<String>,
    /// Event payload (Pusher often double-encodes `data` as a JSON string).
    #[serde(default)]
    pub data: Option<Value>,
}

impl IncomingFrame {
    /// Decodes `data` as `T`, transparently unwrapping double-encoded JSON strings.
    ///
    /// # Errors
    ///
    /// Returns [`RealtimeError::Protocol`] if `data` is missing, or [`RealtimeError::Json`]
    /// if deserialization fails.
    pub fn decode_data<T: DeserializeOwned>(&self) -> Result<T, RealtimeError> {
        let Some(value) = &self.data else {
            return Err(RealtimeError::Protocol(format!(
                "missing data field on event {}",
                self.event
            )));
        };

        if let Some(encoded) = value.as_str() {
            Ok(serde_json::from_str(encoded)?)
        } else {
            Ok(serde_json::from_value(value.clone())?)
        }
    }

    /// Returns `data` parsed as a JSON [`Value`], unwrapping double-encoded JSON strings
    /// when valid JSON.
    #[must_use]
    pub fn parsed_data_value(&self) -> Option<Value> {
        let value = self.data.as_ref()?;
        value.as_str().map_or_else(
            || Some(value.clone()),
            |encoded| {
                serde_json::from_str(encoded)
                    .ok()
                    .or_else(|| Some(value.clone()))
            },
        )
    }
}

/// Payload of `pusher:connection_established`.
#[derive(Debug, Clone, Deserialize)]
pub struct ConnectionEstablished {
    /// Session socket ID required when calling `POST /broadcasting/auth`.
    pub socket_id: String,
    /// Server-recommended inactivity timeout in seconds before sending `pusher:ping`.
    #[serde(default)]
    pub activity_timeout: Option<u64>,
}

/// Serializes a `pusher:ping` frame.
#[must_use]
pub fn encode_ping() -> String {
    format!(r#"{{"event":"{EVENT_PING}","data":{{}}}}"#)
}

/// Serializes a `pusher:pong` frame.
#[must_use]
pub fn encode_pong() -> String {
    format!(r#"{{"event":"{EVENT_PONG}","data":{{}}}}"#)
}

/// Serializes a `pusher:subscribe` frame for an authorized private or presence channel.
///
/// # Errors
///
/// Returns [`RealtimeError::Json`] if serialization fails.
pub fn encode_subscribe(channel: &str, auth: &BroadcastAuth) -> Result<String, RealtimeError> {
    #[derive(Serialize)]
    struct SubscribeData<'a> {
        channel: &'a str,
        auth: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        channel_data: Option<&'a str>,
    }

    #[derive(Serialize)]
    struct SubscribeFrame<'a> {
        event: &'static str,
        data: SubscribeData<'a>,
    }

    let frame = SubscribeFrame {
        event: EVENT_SUBSCRIBE,
        data: SubscribeData {
            channel,
            auth: &auth.auth,
            channel_data: auth.channel_data.as_deref(),
        },
    };
    Ok(serde_json::to_string(&frame)?)
}

/// Serializes a `pusher:unsubscribe` frame.
///
/// # Errors
///
/// Returns [`RealtimeError::Json`] if serialization fails.
pub fn encode_unsubscribe(channel: &str) -> Result<String, RealtimeError> {
    #[derive(Serialize)]
    struct UnsubscribeData<'a> {
        channel: &'a str,
    }

    #[derive(Serialize)]
    struct UnsubscribeFrame<'a> {
        event: &'static str,
        data: UnsubscribeData<'a>,
    }

    let frame = UnsubscribeFrame {
        event: EVENT_UNSUBSCRIBE,
        data: UnsubscribeData { channel },
    };
    Ok(serde_json::to_string(&frame)?)
}

/// Serializes a `client-user_typing` Pusher client event on `presence-channel.<channel_id>`
/// using kChat's `{ action, seq, data: { channel_id, parent_id, user_id } }` presence envelope.
///
/// # Errors
///
/// Returns [`RealtimeError::Json`] if serialization fails.
pub fn encode_client_typing(
    channel_id: Uuid,
    parent_id: Option<Uuid>,
    user_id: Uuid,
    seq: u32,
) -> Result<String, RealtimeError> {
    #[derive(Serialize)]
    struct TypingInner {
        #[serde(rename = "channel_id")]
        channel: Uuid,
        #[serde(rename = "parent_id")]
        parent: String,
        #[serde(rename = "user_id")]
        user: Uuid,
    }

    #[derive(Serialize)]
    struct TypingEnvelope {
        action: &'static str,
        seq: u32,
        data: TypingInner,
    }

    #[derive(Serialize)]
    struct TypingFrame {
        event: &'static str,
        channel: String,
        data: TypingEnvelope,
    }

    let frame = TypingFrame {
        event: EVENT_CLIENT_USER_TYPING,
        channel: presence_channel_name(channel_id),
        data: TypingEnvelope {
            action: EVENT_CLIENT_USER_TYPING,
            seq,
            data: TypingInner {
                channel: channel_id,
                parent: parent_id.map_or_else(String::new, |id| id.to_string()),
                user: user_id,
            },
        },
    };
    Ok(serde_json::to_string(&frame)?)
}
