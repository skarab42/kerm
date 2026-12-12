//! Typed error definitions for [`crate`].

use thiserror::Error;

/// A room entry request that did not receive self-presence confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RoomJoinFailure {
    /// The room rejected the join request.
    #[error("room rejected the join request")]
    Rejected,
    /// The room did not confirm entry before the deadline.
    #[error("room join timed out")]
    TimedOut,
}

/// Error returned by `kerm-meet-rt` signaling operations.
#[derive(Debug, Error)]
pub enum MeetRtError {
    /// Input failed pre-transport validation (room name, display name, endpoint ID, or URL).
    #[error("invalid input for {field}: {reason}")]
    InvalidInput {
        /// Name of the invalid field or parameter.
        field: &'static str,
        /// Human-readable validation failure reason.
        reason: String,
    },

    /// URL construction or parsing failed.
    #[error("invalid WebSocket URL: {0}")]
    InvalidUrl(#[from] url::ParseError),

    /// Underlying WebSocket transport error.
    #[error("WebSocket transport error: {0}")]
    WebSocket(String),

    /// Signaling protocol violation or unexpected server stanza.
    #[error("XMPP signaling protocol error: {0}")]
    Protocol(String),

    /// XMPP handshake or conference allocation timed out.
    #[error("signaling handshake timed out")]
    HandshakeTimeout,

    /// The MUC room did not admit the local occupant.
    #[error(transparent)]
    RoomJoin(#[from] RoomJoinFailure),
}

impl MeetRtError {
    /// Builds a [`MeetRtError::InvalidInput`] with owned reason text.
    #[must_use]
    pub fn invalid_input(field: &'static str, reason: impl Into<String>) -> Self {
        Self::InvalidInput {
            field,
            reason: reason.into(),
        }
    }
}
