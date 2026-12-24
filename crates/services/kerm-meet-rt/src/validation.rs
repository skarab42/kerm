//! Pre-transport validation for room names, display names, endpoint IDs, and WebSocket URLs.

use kerm_core::{MeetDisplayNameError, validate_meet_display_name};
use url::Url;

use crate::MeetRtError;

/// Default production XMPP WebSocket base URL.
pub const DEFAULT_WS_BASE: &str = "wss://kmeet.infomaniak.com/xmpp-websocket";

/// Default production XMPP domain.
pub const DEFAULT_XMPP_DOMAIN: &str = "kmeet.infomaniak.com";

/// Default production MUC domain.
pub const DEFAULT_MUC_DOMAIN: &str = "muc.kmeet.infomaniak.com";

/// Default production Jicofo focus JID.
pub const DEFAULT_FOCUS_JID: &str = "focus.kmeet.infomaniak.com";

const MAX_ROOM_LEN: usize = 128;

/// Validated lowercase room slug (`[a-z0-9._-]`, 1..=128 chars).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RoomName(String);

impl RoomName {
    /// Validates and normalizes a room name (trimmed and lowercased).
    ///
    /// # Errors
    ///
    /// Returns [`MeetRtError::InvalidInput`] if empty, too long, or containing disallowed characters.
    pub fn parse(raw: &str) -> Result<Self, MeetRtError> {
        let normalized = raw.trim().to_ascii_lowercase();
        if normalized.is_empty() || normalized.len() > MAX_ROOM_LEN {
            return Err(MeetRtError::invalid_input(
                "room",
                "must be 1..=128 characters long",
            ));
        }
        if !normalized.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
        }) {
            return Err(MeetRtError::invalid_input(
                "room",
                "must contain only ASCII letters, digits, '-', '_', or '.'",
            ));
        }
        if normalized.contains("..") {
            return Err(MeetRtError::invalid_input("room", "must not contain '..'"));
        }
        Ok(Self(normalized))
    }

    /// Returns the validated room slug.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Validated participant display name (trimmed, control-char free, 1..=64 chars).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayName(String);

impl DisplayName {
    /// Validates a display name.
    ///
    /// # Errors
    ///
    /// Returns [`MeetRtError::InvalidInput`] if empty, too long, or containing control characters.
    pub fn parse(raw: &str) -> Result<Self, MeetRtError> {
        validate_meet_display_name(raw)
            .map(str::to_owned)
            .map(Self)
            .map_err(|err| match err {
                MeetDisplayNameError::InvalidLength => {
                    MeetRtError::invalid_input("display_name", "must be 1..=64 characters long")
                }
                MeetDisplayNameError::ControlChars => MeetRtError::invalid_input(
                    "display_name",
                    "must not contain control characters",
                ),
            })
    }

    /// Returns the validated display name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Validated short MUC endpoint resource identifier (`[a-z0-9]`, 4..=16 chars).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EndpointId(String);

impl EndpointId {
    /// Validates an endpoint ID.
    ///
    /// # Errors
    ///
    /// Returns [`MeetRtError::InvalidInput`] if out of bounds or non-alphanumeric.
    pub fn parse(raw: &str) -> Result<Self, MeetRtError> {
        let trimmed = raw.trim().to_ascii_lowercase();
        if !(4..=16).contains(&trimmed.len())
            || !trimmed
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        {
            return Err(MeetRtError::invalid_input(
                "endpoint_id",
                "must be 4..=16 lowercase ASCII alphanumeric characters",
            ));
        }
        Ok(Self(trimmed))
    }

    /// Generates a deterministic-format random-like 8-char endpoint ID using system time & PID.
    #[must_use]
    pub fn generate() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0_u128, |d| d.as_nanos());
        let mixed = u64::try_from(nanos & u128::from(u64::MAX)).unwrap_or(0)
            ^ u64::from(std::process::id()).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        Self(format!("{:08x}", mixed & 0xffff_ffff))
    }

    /// Returns the validated endpoint ID.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Extracts a [`RoomName`] from either a bare room slug or a full room URL
/// (e.g. `https://kmeet.infomaniak.com/my-room`).
///
/// # Errors
///
/// Returns [`MeetRtError::InvalidInput`] if no valid room slug can be extracted.
pub fn extract_room_from_input(raw: &str) -> Result<RoomName, MeetRtError> {
    let trimmed = raw.trim();
    if let Ok(url) = Url::parse(trimmed)
        && matches!(url.scheme(), "http" | "https")
    {
        let slug = url
            .path_segments()
            .and_then(|mut segs| segs.rfind(|s| !s.is_empty()))
            .ok_or_else(|| MeetRtError::invalid_input("room", "URL has no room path segment"))?;
        return RoomName::parse(slug);
    }
    RoomName::parse(trimmed)
}

/// Builds the RFC 7395 XMPP-over-WebSocket URL with `?room=<slug>` (and optional `?token=<jwt>`).
///
/// # Errors
///
/// Returns [`MeetRtError::InvalidUrl`] or [`MeetRtError::InvalidInput`] if the base URL is invalid.
pub fn build_xmpp_ws_url(
    base: &str,
    room: &RoomName,
    jwt: Option<&str>,
) -> Result<Url, MeetRtError> {
    let mut url = Url::parse(base)?;
    if !matches!(url.scheme(), "ws" | "wss") {
        return Err(MeetRtError::invalid_input(
            "ws_base",
            "must use ws:// or wss:// scheme",
        ));
    }
    let token = jwt.map(str::trim).filter(|t| !t.is_empty());
    if token.is_some()
        && url.scheme() != "wss"
        && kerm_core::parse_loopback_url(base, "ws", false).is_err()
    {
        return Err(MeetRtError::invalid_input(
            "ws_base",
            "must use wss:// (or loopback ws://) when a JWT token is provided",
        ));
    }
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("room", room.as_str());
        if let Some(token) = token {
            pairs.append_pair("token", token);
        }
    }
    Ok(url)
}

/// Returns `true` if `raw` is an allowed Colibri WebSocket bridge-channel URL.
///
/// Requires `wss://` with a non-empty host and rejects any URL containing embedded userinfo.
#[must_use]
pub fn is_allowed_colibri_ws_url(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    if url.host_str().is_none_or(str::is_empty) {
        return false;
    }
    url.scheme() == "wss"
}

#[cfg(test)]
mod tests {
    use super::{RoomName, build_xmpp_ws_url, is_allowed_colibri_ws_url};

    #[test]
    fn xmpp_ws_url_allows_jwt_on_wss_and_loopback_ws_only() -> Result<(), crate::MeetRtError> {
        let room = RoomName::parse("acme-general")?;
        for base in [
            "wss://kmeet.infomaniak.com/xmpp-websocket",
            "ws://127.0.0.1:8080/xmpp-websocket",
            "ws://localhost:8080/xmpp-websocket",
            "ws://[::1]:8080/xmpp-websocket",
        ] {
            let url = build_xmpp_ws_url(base, &room, Some("kerm-demo-meet-jwt"))?;
            assert_eq!(
                url.query(),
                Some("room=acme-general&token=kerm-demo-meet-jwt")
            );
        }

        for rejected in [
            "ws://example.com/xmpp-websocket",
            "ws://192.168.1.5:8080/xmpp-websocket",
            "ws://user:pass@127.0.0.1:8080/xmpp-websocket",
        ] {
            assert!(
                build_xmpp_ws_url(rejected, &room, Some("kerm-demo-meet-jwt")).is_err(),
                "expected {rejected} with JWT to be rejected"
            );
        }
        Ok(())
    }

    #[test]
    fn colibri_ws_url_accepts_wss_only() {
        assert!(is_allowed_colibri_ws_url(
            "wss://kmeet.infomaniak.com/colibri-ws/abc/xyz"
        ));
    }

    #[test]
    fn colibri_ws_url_rejects_plaintext_ws_userinfo_and_other_schemes() {
        assert!(!is_allowed_colibri_ws_url("ws://127.0.0.1:9222/x"));
        assert!(!is_allowed_colibri_ws_url(
            "ws://127.0.0.1:45678/colibri-ws"
        ));
        assert!(!is_allowed_colibri_ws_url(
            "ws://localhost:45678/colibri-ws"
        ));
        assert!(!is_allowed_colibri_ws_url("ws://[::1]:45678/colibri-ws"));
        assert!(!is_allowed_colibri_ws_url(
            "ws://localhost:80@evil.example/colibri-ws"
        ));
        assert!(!is_allowed_colibri_ws_url(
            "ws://127.0.0.1:80@evil.example/colibri-ws"
        ));
        assert!(!is_allowed_colibri_ws_url(
            "wss://user:pass@kmeet.infomaniak.com/colibri-ws"
        ));
        assert!(!is_allowed_colibri_ws_url(
            "wss://user@kmeet.infomaniak.com/colibri-ws"
        ));
        assert!(!is_allowed_colibri_ws_url(
            "wss://:pass@kmeet.infomaniak.com/colibri-ws"
        ));
        assert!(!is_allowed_colibri_ws_url("ws://evil.example/colibri-ws"));
        assert!(!is_allowed_colibri_ws_url("https://kmeet.infomaniak.com/"));
        assert!(!is_allowed_colibri_ws_url("file:///etc/passwd"));
        assert!(!is_allowed_colibri_ws_url("wss://"));
        assert!(!is_allowed_colibri_ws_url("not a url"));
    }
}
