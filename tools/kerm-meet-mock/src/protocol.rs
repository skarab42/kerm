//! RFC 7395 XMPP-over-WebSocket stanza types, namespace constants, parser, and XML builders.

mod build;
mod parse;

pub(crate) use self::{
    build::{
        build_bind_result, build_conference_result, build_extdisco_result, build_groupchat_message,
        build_iq_result, build_presence, build_presence_unavailable, build_sasl_success,
        build_stream_close, build_stream_features, build_stream_open,
    },
    parse::parse_client_stanza,
};

const DEFAULT_DOMAIN: &str = "kmeet.infomaniak.com";

mod ns {
    pub(crate) const CLIENT: &str = "jabber:client";
    pub(crate) const FRAMING: &str = "urn:ietf:params:xml:ns:xmpp-framing";
    pub(crate) const STREAMS: &str = "http://etherx.jabber.org/streams";
    pub(crate) const SASL: &str = "urn:ietf:params:xml:ns:xmpp-sasl";
    pub(crate) const BIND: &str = "urn:ietf:params:xml:ns:xmpp-bind";
    pub(crate) const EXTDISCO: &str = "urn:xmpp:extdisco:2";
    pub(crate) const PING: &str = "urn:xmpp:ping";
    pub(crate) const FOCUS: &str = "http://jitsi.org/protocol/focus";
    pub(crate) const NICK: &str = "http://jabber.org/protocol/nick";
    pub(crate) const MUC_USER: &str = "http://jabber.org/protocol/muc#user";
}

/// Snapshot of a room occupant rendered into an outbound MUC `<presence>` stanza.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PresenceView<'a> {
    pub(crate) endpoint_id: &'a str,
    pub(crate) nick: &'a str,
    pub(crate) audio_muted: bool,
    pub(crate) video_muted: bool,
    pub(crate) raised_hand: bool,
    pub(crate) role: &'a str,
}

/// Parsed inbound MUC `<presence>` stanza from a connected client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClientPresence {
    pub(crate) to: String,
    pub(crate) presence_type: Option<String>,
    pub(crate) nick: Option<String>,
    pub(crate) audio_muted: Option<bool>,
    pub(crate) video_muted: Option<bool>,
    pub(crate) raised_hand: bool,
}

/// Decoded inbound XMPP stanza sent by a `kerm-meet` client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ClientStanza {
    StreamOpen {
        to: String,
    },
    StreamClose,
    SaslAuth,
    BindIq {
        id: String,
    },
    ExtDiscoIq {
        id: String,
        to: String,
    },
    ConferenceIq {
        id: String,
        to: String,
        room: String,
    },
    PingIq {
        id: String,
        to: String,
    },
    Presence(ClientPresence),
    GroupChat {
        to: String,
        body: String,
    },
    Unknown,
}
