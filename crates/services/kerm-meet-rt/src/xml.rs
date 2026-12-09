//! RFC 7395 XMPP-over-WebSocket stanza builders (XML-escaped) and parser entrypoints.

mod jingle_build;
mod parse;

pub use jingle_build::{build_iq_result, build_jingle_session_accept};
pub use parse::{IncomingStanza, PresenceStanza, parse_stanza};
use quick_xml::escape::escape;

/// Supported Jitsi Jingle/WebRTC features advertised in `disco#info` responses.
pub const DISCO_FEATURES: &[&str] = &[
    "urn:xmpp:jingle:1",
    "urn:xmpp:jingle:apps:rtp:1",
    "urn:xmpp:jingle:apps:rtp:audio",
    "urn:xmpp:jingle:apps:rtp:video",
    "urn:xmpp:jingle:transports:ice-udp:1",
    "urn:xmpp:jingle:apps:dtls:0",
    "urn:ietf:rfc:5888",
    "urn:ietf:rfc:5761",
    "http://jitsi.org/tcc",
    "http://jitsi.org/protocol/colibri",
    "urn:xmpp:jingle:transports:dtls-sctp:1",
    "http://jitsi.org/json-encoded-sources",
];

/// Local participant presence flags broadcast to the MUC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalPresence {
    /// True when microphone is muted.
    pub audio_muted: bool,
    /// True when camera is off.
    pub video_muted: bool,
    /// True when hand is raised.
    pub raised_hand: bool,
}

impl Default for LocalPresence {
    fn default() -> Self {
        Self {
            audio_muted: true,
            video_muted: true,
            raised_hand: false,
        }
    }
}

/// Builds an RFC 7395 `<open>` framing stanza.
#[must_use]
pub fn build_stream_open(domain: &str) -> String {
    let dom = escape(domain);
    format!(r#"<open to="{dom}" version="1.0" xmlns="urn:ietf:params:xml:ns:xmpp-framing"/>"#)
}

/// Builds an RFC 7395 `<close>` framing stanza.
#[must_use]
pub const fn build_stream_close() -> &'static str {
    r#"<close xmlns="urn:ietf:params:xml:ns:xmpp-framing"/>"#
}

/// Builds a SASL `ANONYMOUS` `<auth>` stanza.
#[must_use]
pub const fn build_sasl_anonymous() -> &'static str {
    r#"<auth mechanism="ANONYMOUS" xmlns="urn:ietf:params:xml:ns:xmpp-sasl"/>"#
}

/// Builds a resource `<bind>` IQ stanza.
#[must_use]
pub fn build_bind_iq(id: &str) -> String {
    let id = escape(id);
    format!(
        r#"<iq id="{id}" type="set" xmlns="jabber:client"><bind xmlns="urn:ietf:params:xml:ns:xmpp-bind"/></iq>"#
    )
}

/// Builds an XEP-0215 external services discovery IQ (`urn:xmpp:extdisco:2`).
#[must_use]
pub fn build_extdisco_iq(id: &str, domain: &str) -> String {
    let id = escape(id);
    let dom = escape(domain);
    format!(
        r#"<iq id="{id}" to="{dom}" type="get" xmlns="jabber:client"><services xmlns="urn:xmpp:extdisco:2"/></iq>"#
    )
}

/// Builds a Jicofo conference allocation IQ (`http://jitsi.org/protocol/focus`).
#[must_use]
pub fn build_conference_iq(id: &str, focus_jid: &str, room_jid: &str) -> String {
    let id = escape(id);
    let focus = escape(focus_jid);
    let room = escape(room_jid);
    format!(
        r#"<iq id="{id}" to="{focus}" type="set" xmlns="jabber:client"><conference xmlns="http://jitsi.org/protocol/focus" room="{room}"><property name="openBridgeChannel" value="true"/></conference></iq>"#
    )
}

/// Builds a MUC `<presence>` stanza (initial join when `include_muc_x` is `true`, or update).
#[must_use]
pub fn build_muc_presence(
    room_jid: &str,
    endpoint_id: &str,
    nick: &str,
    flags: LocalPresence,
    include_muc_x: bool,
) -> String {
    let to_raw = format!("{room_jid}/{endpoint_id}");
    let to = escape(&to_raw);
    let nick_esc = escape(nick);
    let muc_x = if include_muc_x {
        r#"<x xmlns="http://jabber.org/protocol/muc"/>"#
    } else {
        ""
    };
    let hand = if flags.raised_hand {
        "<jitsi_participant_raisedHand>1</jitsi_participant_raisedHand>"
    } else {
        ""
    };
    let audio = flags.audio_muted;
    let video = flags.video_muted;
    format!(
        r#"<presence to="{to}" xmlns="jabber:client">{muc_x}<nick xmlns="http://jabber.org/protocol/nick">{nick_esc}</nick><audiomuted>{audio}</audiomuted><videomuted>{video}</videomuted><jitsi_participant_codecType>vp8</jitsi_participant_codecType><jitsi_participant_codecList>vp8</jitsi_participant_codecList>{hand}<c xmlns="http://jabber.org/protocol/caps" hash="sha-1" node="http://jitsi.org/jitsimeet" ver="kerm1"/></presence>"#
    )
}

/// Builds a MUC leave `<presence type="unavailable"/>` stanza.
#[must_use]
pub fn build_muc_leave(room_jid: &str, endpoint_id: &str) -> String {
    let to_raw = format!("{room_jid}/{endpoint_id}");
    let to = escape(&to_raw);
    format!(r#"<presence to="{to}" type="unavailable" xmlns="jabber:client"/>"#)
}

/// Builds an in-room `<message type="groupchat">` stanza.
#[must_use]
pub fn build_groupchat_message(room_jid: &str, body: &str) -> String {
    let to = escape(room_jid);
    let body_esc = escape(body);
    format!(
        r#"<message to="{to}" type="groupchat" xmlns="jabber:client"><body>{body_esc}</body></message>"#
    )
}

/// Builds a `disco#info` capability result IQ replying to Jicofo.
#[must_use]
pub fn build_disco_info_result(to: &str, id: &str) -> String {
    let to = escape(to);
    let id = escape(id);
    let mut out = format!(
        r#"<iq to="{to}" id="{id}" type="result" xmlns="jabber:client"><query xmlns="http://jabber.org/protocol/disco#info">"#
    );
    for feature in DISCO_FEATURES {
        out.push_str(r#"<feature var=""#);
        out.push_str(feature);
        out.push_str(r#""/>"#);
    }
    out.push_str("</query></iq>");
    out
}

/// Builds an XEP-0199 client keepalive ping IQ (`<iq type="get"><ping xmlns="urn:xmpp:ping"/></iq>`).
#[must_use]
pub fn build_ping_iq(id: &str, to: &str) -> String {
    let id = escape(id);
    let to = escape(to);
    format!(
        r#"<iq id="{id}" to="{to}" type="get" xmlns="jabber:client"><ping xmlns="urn:xmpp:ping"/></iq>"#
    )
}

/// Builds an XEP-0199 ping result IQ (`<iq type="result"/>`).
#[must_use]
pub fn build_ping_result(to: &str, id: &str) -> String {
    let to = escape(to);
    let id = escape(id);
    format!(r#"<iq to="{to}" id="{id}" type="result" xmlns="jabber:client"/>"#)
}
