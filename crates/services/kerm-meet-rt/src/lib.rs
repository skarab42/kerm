//! Pure-Rust XMPP-over-WebSocket (RFC 7395), MUC, and Jingle signaling client for `kerm-meet`.

pub mod error;
pub mod event;
pub mod session;
pub mod validation;
pub mod xml;

pub use error::MeetRtError;
pub use event::{
    ConnectionState, ExtDiscoService, JingleContent, JingleOffer, MediaFlags, MeetCommand,
    MeetEvent, Participant, RoomMessage,
};
pub use session::{MeetSessionConfig, run_session};
pub use validation::{
    DisplayName, EndpointId, RoomName, build_xmpp_ws_url, extract_room_from_input,
};
