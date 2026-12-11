//! Typed error definitions for [`crate`].

use thiserror::Error;

/// Error returned by `kerm-meet-media` SDP, `WebRTC`, TURN, codec, or I/O operations.
#[derive(Debug, Error)]
pub enum MeetMediaError {
    /// Failed to translate a Jingle offer/answer to or from SDP.
    #[error("Jingle/SDP conversion error: {0}")]
    Sdp(String),

    /// `str0m` `WebRTC` negotiation or transport failure.
    #[error("WebRTC error: {0}")]
    WebRtc(String),

    /// TURN relay connection or allocation failure (credentials redacted).
    #[error("TURN relay error: {0}")]
    Turn(String),

    /// Opus encoder/decoder initialization or frame error.
    #[error("Opus codec error: {0}")]
    Codec(String),

    /// Underlying socket I/O error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
