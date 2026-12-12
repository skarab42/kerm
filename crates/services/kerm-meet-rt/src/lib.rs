//! Pure-Rust XMPP-over-WebSocket (RFC 7395), MUC, and Jingle signaling client for `kerm-meet`.

pub mod error;
pub mod event;
pub mod jingle;
pub mod session;
pub mod tls;
pub mod validation;
pub mod xml;

pub use error::{MeetRtError, RoomJoinFailure};
pub use event::{
    ConnectionState, ExtDiscoService, MediaFlags, MeetCommand, MeetEvent, Participant, RoomMessage,
};
pub use jingle::{
    JingleAnswer, JingleCandidate, JingleContent, JingleFingerprint, JingleHeaderExt, JingleOffer,
    JinglePayloadType, JingleSctpMap, JingleSource, JingleSourceContent, JingleSourceUpdate,
    JingleTransport,
};
pub use session::{MeetSessionConfig, run_session};
pub use tls::{default_crypto_provider, ensure_rustls_provider};
pub use validation::{
    DisplayName, EndpointId, RoomName, build_xmpp_ws_url, extract_room_from_input,
    is_allowed_colibri_ws_url,
};
