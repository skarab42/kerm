//! RFC 7395 XMPP-over-WebSocket stanza builders (XML-escaped) and parser entrypoints.

mod jingle_build;
mod parse;

pub use jingle_build::build_jingle_session_accept;
pub use parse::{IncomingStanza, PresenceStanza, parse_stanza};
use quick_xml::escape::escape;

use crate::MediaFlags;

/// Shared XMPP, Jitsi, and Jingle XML namespace URIs.
pub(crate) mod ns {
    pub(crate) const JABBER_CLIENT: &str = "jabber:client";
    pub(crate) const XMPP_FRAMING: &str = "urn:ietf:params:xml:ns:xmpp-framing";
    pub(crate) const XMPP_SASL: &str = "urn:ietf:params:xml:ns:xmpp-sasl";
    pub(crate) const XMPP_BIND: &str = "urn:ietf:params:xml:ns:xmpp-bind";
    pub(crate) const EXTDISCO: &str = "urn:xmpp:extdisco:2";
    pub(crate) const DISCO_INFO: &str = "http://jabber.org/protocol/disco#info";
    pub(crate) const PING: &str = "urn:xmpp:ping";
    pub(crate) const MUC: &str = "http://jabber.org/protocol/muc";
    pub(crate) const NICK: &str = "http://jabber.org/protocol/nick";
    pub(crate) const CAPS: &str = "http://jabber.org/protocol/caps";
    pub(crate) const JITSI_FOCUS: &str = "http://jitsi.org/protocol/focus";
    pub(crate) const JITSI_TCC: &str = "http://jitsi.org/tcc";
    pub(crate) const JITSI_COLIBRI: &str = "http://jitsi.org/protocol/colibri";
    pub(crate) const JITSI_JSON_SOURCES: &str = "http://jitsi.org/json-encoded-sources";
    pub(crate) const JINGLE: &str = "urn:xmpp:jingle:1";
    pub(crate) const JINGLE_GROUPING: &str = "urn:xmpp:jingle:apps:grouping:0";
    pub(crate) const JINGLE_RTP: &str = "urn:xmpp:jingle:apps:rtp:1";
    pub(crate) const JINGLE_RTP_AUDIO: &str = "urn:xmpp:jingle:apps:rtp:audio";
    pub(crate) const JINGLE_RTP_VIDEO: &str = "urn:xmpp:jingle:apps:rtp:video";
    pub(crate) const JINGLE_RTP_HDREXT: &str = "urn:xmpp:jingle:apps:rtp:rtp-hdrext:0";
    pub(crate) const JINGLE_RTCP_FB: &str = "urn:xmpp:jingle:apps:rtp:rtcp-fb:0";
    pub(crate) const JINGLE_SSMA: &str = "urn:xmpp:jingle:apps:rtp:ssma:0";
    pub(crate) const JINGLE_ICE_UDP: &str = "urn:xmpp:jingle:transports:ice-udp:1";
    pub(crate) const JINGLE_DTLS: &str = "urn:xmpp:jingle:apps:dtls:0";
    pub(crate) const JINGLE_DTLS_SCTP: &str = "urn:xmpp:jingle:transports:dtls-sctp:1";
    pub(crate) const RFC_5888: &str = "urn:ietf:rfc:5888";
    pub(crate) const RFC_5761: &str = "urn:ietf:rfc:5761";
}

/// Supported Jitsi Jingle/WebRTC features advertised in `disco#info` responses.
pub const DISCO_FEATURES: &[&str] = &[
    ns::JINGLE,
    ns::JINGLE_RTP,
    ns::JINGLE_RTP_AUDIO,
    ns::JINGLE_RTP_VIDEO,
    ns::JINGLE_ICE_UDP,
    ns::JINGLE_DTLS,
    ns::RFC_5888,
    ns::RFC_5761,
    ns::JITSI_TCC,
    ns::JITSI_COLIBRI,
    ns::JINGLE_DTLS_SCTP,
    ns::JITSI_JSON_SOURCES,
];

/// Builds an RFC 7395 `<open>` framing stanza.
#[must_use]
pub fn build_stream_open(domain: &str) -> String {
    let dom = escape(domain);
    format!(
        r#"<open to="{dom}" version="1.0" xmlns="{}"/>"#,
        ns::XMPP_FRAMING
    )
}

/// Builds an RFC 7395 `<close>` framing stanza.
#[must_use]
pub fn build_stream_close() -> String {
    format!(r#"<close xmlns="{}"/>"#, ns::XMPP_FRAMING)
}

/// Builds a SASL `ANONYMOUS` `<auth>` stanza.
#[must_use]
pub fn build_sasl_anonymous() -> String {
    format!(r#"<auth mechanism="ANONYMOUS" xmlns="{}"/>"#, ns::XMPP_SASL)
}

/// Builds a resource `<bind>` IQ stanza.
#[must_use]
pub fn build_bind_iq(id: &str) -> String {
    let id = escape(id);
    format!(
        r#"<iq id="{id}" type="set" xmlns="{}"><bind xmlns="{}"/></iq>"#,
        ns::JABBER_CLIENT,
        ns::XMPP_BIND
    )
}

/// Builds an XEP-0215 external services discovery IQ (`urn:xmpp:extdisco:2`).
#[must_use]
pub fn build_extdisco_iq(id: &str, domain: &str) -> String {
    let id = escape(id);
    let dom = escape(domain);
    format!(
        r#"<iq id="{id}" to="{dom}" type="get" xmlns="{}"><services xmlns="{}"/></iq>"#,
        ns::JABBER_CLIENT,
        ns::EXTDISCO
    )
}

/// Builds a Jicofo conference allocation IQ (`http://jitsi.org/protocol/focus`).
#[must_use]
pub fn build_conference_iq(id: &str, focus_jid: &str, room_jid: &str) -> String {
    let id = escape(id);
    let focus = escape(focus_jid);
    let room = escape(room_jid);
    format!(
        r#"<iq id="{id}" to="{focus}" type="set" xmlns="{}"><conference xmlns="{}" room="{room}"><property name="openBridgeChannel" value="true"/></conference></iq>"#,
        ns::JABBER_CLIENT,
        ns::JITSI_FOCUS
    )
}

/// Builds a MUC `<presence>` stanza (initial join when `include_muc_x` is `true`, or update).
#[must_use]
pub fn build_muc_presence(
    room_jid: &str,
    endpoint_id: &str,
    nick: &str,
    flags: MediaFlags,
    include_muc_x: bool,
) -> String {
    let to_raw = format!("{room_jid}/{endpoint_id}");
    let to = escape(&to_raw);
    let nick_esc = escape(nick);
    let muc_x = if include_muc_x {
        format!(r#"<x xmlns="{}"/>"#, ns::MUC)
    } else {
        String::new()
    };
    let hand = if flags.raised_hand {
        "<jitsi_participant_raisedHand>1</jitsi_participant_raisedHand>"
    } else {
        ""
    };
    let audio = flags.audio_muted;
    let video = flags.video_muted;
    format!(
        r#"<presence to="{to}" xmlns="{}">{muc_x}<nick xmlns="{}">{nick_esc}</nick><audiomuted>{audio}</audiomuted><videomuted>{video}</videomuted><jitsi_participant_codecType>vp8</jitsi_participant_codecType><jitsi_participant_codecList>vp8</jitsi_participant_codecList>{hand}<c xmlns="{}" hash="sha-1" node="http://jitsi.org/jitsimeet" ver="kerm1"/></presence>"#,
        ns::JABBER_CLIENT,
        ns::NICK,
        ns::CAPS
    )
}

/// Builds a MUC leave `<presence type="unavailable"/>` stanza.
#[must_use]
pub fn build_muc_leave(room_jid: &str, endpoint_id: &str) -> String {
    let to_raw = format!("{room_jid}/{endpoint_id}");
    let to = escape(&to_raw);
    format!(
        r#"<presence to="{to}" type="unavailable" xmlns="{}"/>"#,
        ns::JABBER_CLIENT
    )
}

/// Builds an in-room `<message type="groupchat">` stanza.
#[must_use]
pub fn build_groupchat_message(room_jid: &str, body: &str) -> String {
    let to = escape(room_jid);
    let body_esc = escape(body);
    format!(
        r#"<message to="{to}" type="groupchat" xmlns="{}"><body>{body_esc}</body></message>"#,
        ns::JABBER_CLIENT
    )
}

/// Builds a `disco#info` capability result IQ replying to Jicofo.
#[must_use]
pub fn build_disco_info_result(to: &str, id: &str) -> String {
    let to = escape(to);
    let id = escape(id);
    let mut out = format!(
        r#"<iq to="{to}" id="{id}" type="result" xmlns="{}"><query xmlns="{}">"#,
        ns::JABBER_CLIENT,
        ns::DISCO_INFO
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
        r#"<iq id="{id}" to="{to}" type="get" xmlns="{}"><ping xmlns="{}"/></iq>"#,
        ns::JABBER_CLIENT,
        ns::PING
    )
}

/// Builds an empty XMPP `<iq type="result"/>` acknowledging a `get` or `set` IQ (e.g. XEP-0199 ping or Jingle).
#[must_use]
pub fn build_iq_result(to: &str, id: &str) -> String {
    let to = escape(to);
    let id = escape(id);
    format!(
        r#"<iq to="{to}" id="{id}" type="result" xmlns="{}"/>"#,
        ns::JABBER_CLIENT
    )
}
