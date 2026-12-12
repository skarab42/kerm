//! Session configuration and JWT redaction helpers for `kerm-meet-rt`.

use std::{fmt, time::Duration};

use crate::{
    DisplayName, EndpointId, RoomName,
    validation::{DEFAULT_FOCUS_JID, DEFAULT_MUC_DOMAIN, DEFAULT_WS_BASE, DEFAULT_XMPP_DOMAIN},
};

const DEFAULT_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
const DEFAULT_EXTDISCO_TIMEOUT: Duration = Duration::from_millis(1_500);
const DEFAULT_KEEPALIVE_INTERVAL: Duration = Duration::from_secs(25);

/// Configuration for [`crate::run_session`].
///
/// Redacts `jwt` in [`fmt::Debug`].
#[derive(Clone)]
pub struct MeetSessionConfig {
    /// WebSocket endpoint base URL (defaults to production `wss://kmeet.infomaniak.com/xmpp-websocket`).
    pub ws_base: String,
    /// XMPP domain (`kmeet.infomaniak.com`).
    pub xmpp_domain: String,
    /// MUC host (`muc.kmeet.infomaniak.com`).
    pub muc_domain: String,
    /// Jicofo focus JID (`focus.kmeet.infomaniak.com`).
    pub focus_jid: String,
    /// Target room slug.
    pub room: RoomName,
    /// Local participant display name.
    pub display_name: DisplayName,
    /// Local MUC endpoint resource ID.
    pub endpoint_id: EndpointId,
    /// Optional JWT for authenticated rooms (redacted in logs).
    pub jwt: Option<String>,
    /// Handshake timeout per step.
    pub handshake_timeout: Duration,
    /// Maximum wait for optional XEP-0215 TURN/STUN discovery before joining the MUC.
    pub extdisco_timeout: Duration,
    /// Interval between client-initiated XEP-0199 keepalive pings.
    pub keepalive_interval: Duration,
}

impl fmt::Debug for MeetSessionConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MeetSessionConfig")
            .field("ws_base", &self.ws_base)
            .field("xmpp_domain", &self.xmpp_domain)
            .field("muc_domain", &self.muc_domain)
            .field("focus_jid", &self.focus_jid)
            .field("room", &self.room)
            .field("display_name", &self.display_name)
            .field("endpoint_id", &self.endpoint_id)
            .field("jwt", &self.jwt.as_ref().map(|_| "[REDACTED]"))
            .field("handshake_timeout", &self.handshake_timeout)
            .field("extdisco_timeout", &self.extdisco_timeout)
            .field("keepalive_interval", &self.keepalive_interval)
            .finish()
    }
}

impl MeetSessionConfig {
    /// Builds a production configuration for joining `room` as `display_name`.
    #[must_use]
    pub fn production(room: RoomName, display_name: DisplayName) -> Self {
        Self {
            ws_base: DEFAULT_WS_BASE.to_owned(),
            xmpp_domain: DEFAULT_XMPP_DOMAIN.to_owned(),
            muc_domain: DEFAULT_MUC_DOMAIN.to_owned(),
            focus_jid: DEFAULT_FOCUS_JID.to_owned(),
            room,
            display_name,
            endpoint_id: EndpointId::generate(),
            jwt: None,
            handshake_timeout: DEFAULT_HANDSHAKE_TIMEOUT,
            extdisco_timeout: DEFAULT_EXTDISCO_TIMEOUT,
            keepalive_interval: DEFAULT_KEEPALIVE_INTERVAL,
        }
    }

    /// Returns `<room>@<muc_domain>`.
    #[must_use]
    pub fn room_jid(&self) -> String {
        format!("{}@{}", self.room.as_str(), self.muc_domain)
    }

    /// Returns `<room>@<muc_domain>/focus`, the MUC occupant JID used by Jicofo.
    #[must_use]
    pub fn room_focus_jid(&self) -> String {
        format!("{}/focus", self.room_jid())
    }

    /// Returns the full MUC JID of the session's own occupant.
    pub(super) fn occupant_jid(&self) -> String {
        format!("{}/{}", self.room_jid(), self.endpoint_id.as_str())
    }
}

pub(super) fn sanitize_connect_error(raw: &str, jwt: Option<&str>) -> String {
    let mut sanitized = redact_query_token(raw);
    if let Some(secret) = jwt.map(str::trim).filter(|s| !s.is_empty()) {
        sanitized = sanitized.replace(secret, "[REDACTED]");
    }
    sanitized
}

fn redact_query_token(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(idx) = rest.find("token=") {
        let value_start = idx + "token=".len();
        out.push_str(&rest[..value_start]);
        out.push_str("[REDACTED]");
        let after = &rest[value_start..];
        let value_end = after
            .find(['&', ' ', '\t', '\r', '\n', '\'', '"', ')', '>'])
            .unwrap_or(after.len());
        rest = &after[value_end..];
    }
    out.push_str(rest);
    out
}
