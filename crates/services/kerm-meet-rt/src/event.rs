//! Domain events, participant snapshots, Jingle offer metadata, and commands for `kerm-meet-rt`.

use std::fmt;

/// High-level signaling connection lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {
    /// Not connected to a room.
    Disconnected,
    /// Opening WebSocket and running XMPP/MUC handshake.
    Connecting,
    /// Joined the room MUC and receiving live presence/chat/Jingle stanzas.
    Connected,
}

/// Live audio/video/hand presence flags for a room participant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaFlags {
    /// True when the participant's microphone is muted.
    pub audio_muted: bool,
    /// True when the participant's camera is muted/off.
    pub video_muted: bool,
    /// True when the participant has raised their hand.
    pub raised_hand: bool,
}

impl Default for MediaFlags {
    fn default() -> Self {
        Self {
            audio_muted: true,
            video_muted: true,
            raised_hand: false,
        }
    }
}

/// A live room participant tracked via MUC `<presence>` stanzas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Participant {
    /// Short MUC resource identifier (e.g. `"a1b2c3d4"`).
    pub endpoint_id: String,
    /// Human-readable display name (`<nick>`), falling back to `endpoint_id`.
    pub nick: String,
    /// Live microphone, camera, and raised-hand flags.
    pub media: MediaFlags,
    /// Optional MUC role (`"moderator"`, `"participant"`, etc.).
    pub role: Option<String>,
    /// True when this entry represents the local `kerm-meet` endpoint.
    pub is_self: bool,
}

/// An in-room text chat message (`<message type="groupchat">`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomMessage {
    /// Sender's MUC endpoint ID.
    pub sender_id: String,
    /// Display name resolved at receipt time.
    pub sender_nick: String,
    /// Plain-text message body.
    pub body: String,
    /// Unix epoch milliseconds when received locally.
    pub timestamp_ms: i64,
    /// True when sent by the local endpoint.
    pub is_self: bool,
}

/// External TURN/STUN relay service returned by XEP-0215 (`urn:xmpp:extdisco:2`).
///
/// Redacts `password` in [`fmt::Debug`].
#[derive(Clone, PartialEq, Eq)]
pub struct ExtDiscoService {
    /// Service type (`"turns"`, `"turn"`, `"stun"`).
    pub service_type: String,
    /// Relay hostname.
    pub host: String,
    /// Relay port.
    pub port: u16,
    /// Transport protocol (`"tcp"`, `"udp"`).
    pub transport: String,
    /// Optional ephemeral TURN username.
    pub username: Option<String>,
    /// Optional ephemeral TURN credential (never printed in `Debug`).
    pub password: Option<String>,
}

impl fmt::Debug for ExtDiscoService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExtDiscoService")
            .field("service_type", &self.service_type)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("transport", &self.transport)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

/// Parsed media content summary inside a Jicofo Jingle `session-initiate` offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JingleContent {
    /// Content name (`"audio"`, `"video"`, `"data"`).
    pub name: String,
    /// Media type (`"audio"`, `"video"`, or empty for application/data).
    pub media: String,
    /// Advertised RTP payload names (e.g. `"opus/48000"`, `"VP8/90000"`).
    pub codecs: Vec<String>,
    /// Number of ICE candidates offered for this content.
    pub candidate_count: usize,
    /// DTLS fingerprint hash algorithm (`"sha-256"`), if present.
    pub dtls_hash: Option<String>,
}

/// Parsed summary of an incoming Jingle `session-initiate` from Jicofo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JingleOffer {
    /// Jingle session identifier (`sid`).
    pub sid: String,
    /// Initiator JID.
    pub initiator: String,
    /// Media contents offered by JVB.
    pub contents: Vec<JingleContent>,
}

/// Outbound events emitted by [`crate::run_session`] to the UI runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeetEvent {
    /// Signaling connection state changed.
    ConnectionChanged(ConnectionState),
    /// Successfully joined the room MUC as `local_endpoint_id`.
    JoinedRoom {
        /// Normalized room slug.
        room: String,
        /// Assigned local MUC endpoint ID.
        local_endpoint_id: String,
    },
    /// Discovered external TURN/STUN services via XEP-0215.
    ExtDiscoServices(Vec<ExtDiscoService>),
    /// A participant joined or updated their presence in the room.
    ParticipantUpserted(Participant),
    /// A participant left the room.
    ParticipantLeft {
        /// Departed participant's MUC endpoint ID.
        endpoint_id: String,
    },
    /// An in-room text chat message arrived.
    MessageReceived(RoomMessage),
    /// Jicofo sent a Jingle `session-initiate` offer (ready for Lot 2 `WebRTC`).
    JingleOfferReceived(JingleOffer),
    /// Non-fatal or terminal signaling error message.
    Error(String),
}

/// Commands sent from the UI runtime into [`crate::run_session`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeetCommand {
    /// Send a plain-text groupchat message to the room.
    SendChat(String),
    /// Broadcast updated local microphone mute state via MUC presence.
    SetAudioMuted(bool),
    /// Broadcast updated local camera mute state via MUC presence.
    SetVideoMuted(bool),
    /// Broadcast updated local raised-hand state via MUC presence.
    SetRaisedHand(bool),
    /// Cleanly leave the MUC and close the WebSocket.
    Disconnect,
}
