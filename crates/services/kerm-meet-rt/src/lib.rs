//! Pure-Rust XMPP-over-WebSocket (RFC 7395), MUC, and Jingle signaling client for `kerm-meet`.

pub mod error;
pub mod event;
pub mod jingle;
pub mod meet_api;
pub mod session;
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
pub use meet_api::{
    CodeResolveError, PROFILE_URL, WELCOME_CODE_BASE, fetch_profile_display_name,
    load_profile_token, parse_profile_display_name, resolve_meeting_code,
};
pub use session::{MeetSessionConfig, run_session};
pub use validation::{
    DisplayName, EndpointId, RoomName, build_xmpp_ws_url, extract_room_from_input,
    is_allowed_colibri_ws_url,
};
