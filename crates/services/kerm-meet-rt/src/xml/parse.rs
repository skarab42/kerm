//! Streaming `quick-xml` parser for incoming XMPP/MUC/Jingle stanzas.

mod iq;

use quick_xml::{
    Reader, XmlVersion,
    events::{BytesStart, BytesText, Event},
};

use crate::event::{ExtDiscoService, JingleOffer};

/// Parsed MUC `<presence>` stanza fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresenceStanza {
    /// Sender's full MUC JID (`room@muc.../endpoint_id`).
    pub from: String,
    /// Optional presence `type` attribute (`"unavailable"`, `"error"`, etc.).
    pub presence_type: Option<String>,
    /// Display name from `<nick>`.
    pub nick: Option<String>,
    /// Microphone mute state from `<audiomuted>`.
    pub audio_muted: Option<bool>,
    /// Camera mute state from `<videomuted>`.
    pub video_muted: Option<bool>,
    /// Raised-hand state from `<jitsi_participant_raisedHand>`.
    pub raised_hand: Option<bool>,
    /// Optional MUC role from `<item role="..."/>`.
    pub role: Option<String>,
}

/// Decoded inbound XMPP stanza.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IncomingStanza {
    /// `<open .../>` framing response.
    StreamOpen,
    /// `<stream:features>` advertising SASL or resource bind.
    StreamFeatures {
        /// True when `ANONYMOUS` SASL mechanism is advertised.
        has_anonymous: bool,
        /// True when `<bind>` is advertised.
        has_bind: bool,
    },
    /// `<success xmlns="urn:ietf:params:xml:ns:xmpp-sasl"/>`.
    SaslSuccess,
    /// `<failure xmlns="urn:ietf:params:xml:ns:xmpp-sasl">`.
    SaslFailure,
    /// Resource `<bind>` result IQ containing the assigned full JID.
    BindResult {
        /// Assigned full JID.
        jid: String,
    },
    /// XEP-0215 external TURN/STUN services result IQ.
    ExtDiscoResult(Vec<ExtDiscoService>),
    /// Jicofo conference allocation result IQ.
    ConferenceReady {
        /// Whether Jicofo reported `ready="true"`.
        ready: bool,
    },
    /// MUC participant presence stanza.
    Presence(PresenceStanza),
    /// In-room groupchat text message.
    GroupChatMessage {
        /// Sender MUC JID (`room@muc.../endpoint_id`).
        from: String,
        /// Message body text.
        body: String,
    },
    /// Incoming `disco#info` capability query from Jicofo.
    DiscoInfoQuery {
        /// Query sender JID.
        from: String,
        /// IQ identifier to echo in the result.
        id: String,
    },
    /// Incoming XEP-0199 ping IQ.
    Ping {
        /// Sender JID.
        from: String,
        /// IQ identifier to echo in the result.
        id: String,
    },
    /// Incoming Jingle `session-initiate` offer from Jicofo.
    JingleOffer(JingleOffer),
    /// IQ or stream error stanza.
    Error(String),
    /// Unhandled or informational stanza safely ignored.
    Unknown,
}

/// Parses a single XMPP-over-WebSocket XML stanza into an [`IncomingStanza`].
#[must_use]
pub fn parse_stanza(raw: &str) -> IncomingStanza {
    let mut reader = Reader::from_str(raw);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e) | Event::Empty(ref e)) => {
                return dispatch_root(e, raw);
            }
            Ok(Event::Eof) | Err(_) => return IncomingStanza::Unknown,
            _ => {}
        }
        buf.clear();
    }
}

fn dispatch_root(root: &BytesStart<'_>, raw: &str) -> IncomingStanza {
    match local_name(root.name().as_ref()) {
        b"open" => IncomingStanza::StreamOpen,
        b"features" => parse_features(raw),
        b"success" => IncomingStanza::SaslSuccess,
        b"failure" => IncomingStanza::SaslFailure,
        b"presence" => parse_presence(root, raw),
        b"message" => parse_message(root, raw),
        b"iq" => iq::parse_iq(root, raw),
        b"error" => IncomingStanza::Error(raw.chars().take(180).collect()),
        _ => IncomingStanza::Unknown,
    }
}

fn parse_features(raw: &str) -> IncomingStanza {
    let mut reader = Reader::from_str(raw);
    let mut buf = Vec::new();
    let mut has_anonymous = false;
    let mut has_bind = false;
    let mut in_mechanism = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e) | Event::Empty(ref e)) => match local_name(e.name().as_ref()) {
                b"mechanism" => in_mechanism = true,
                b"bind" => has_bind = true,
                _ => {}
            },
            Ok(Event::Text(ref e)) if in_mechanism => {
                if decode_text(e).is_some_and(|t| t.trim() == "ANONYMOUS") {
                    has_anonymous = true;
                }
            }
            Ok(Event::End(ref e)) if local_name(e.name().as_ref()) == b"mechanism" => {
                in_mechanism = false;
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    IncomingStanza::StreamFeatures {
        has_anonymous,
        has_bind,
    }
}

fn parse_presence(root: &BytesStart<'_>, raw: &str) -> IncomingStanza {
    let mut stanza = PresenceStanza {
        from: attr(root, b"from").unwrap_or_default(),
        presence_type: attr(root, b"type"),
        nick: None,
        audio_muted: None,
        video_muted: None,
        raised_hand: None,
        role: None,
    };

    let mut reader = Reader::from_str(raw);
    let mut buf = Vec::new();
    let mut current_tag = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                current_tag = local_name(e.name().as_ref()).to_vec();
                if current_tag == b"item" {
                    stanza.role = attr(e, b"role");
                }
            }
            Ok(Event::Empty(ref e)) => {
                if local_name(e.name().as_ref()) == b"item" {
                    stanza.role = attr(e, b"role");
                }
            }
            Ok(Event::Text(ref e)) => apply_presence_text(&current_tag, e, &mut stanza),
            Ok(Event::End(_)) => current_tag.clear(),
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    IncomingStanza::Presence(stanza)
}

fn apply_presence_text(tag: &[u8], text: &BytesText<'_>, stanza: &mut PresenceStanza) {
    let Some(decoded) = decode_text(text) else {
        return;
    };
    let val = decoded.trim();
    match tag {
        b"nick" if !val.is_empty() => stanza.nick = Some(val.to_owned()),
        b"audiomuted" => stanza.audio_muted = Some(val == "true"),
        b"videomuted" => stanza.video_muted = Some(val == "true"),
        b"jitsi_participant_raisedHand" => {
            stanza.raised_hand = Some(!val.is_empty() && val != "0" && val != "false");
        }
        _ => {}
    }
}

fn parse_message(root: &BytesStart<'_>, raw: &str) -> IncomingStanza {
    if attr(root, b"type").as_deref() != Some("groupchat") {
        return IncomingStanza::Unknown;
    }
    let from = attr(root, b"from").unwrap_or_default();
    let mut reader = Reader::from_str(raw);
    let mut buf = Vec::new();
    let mut in_body = false;
    let mut body = String::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) if local_name(e.name().as_ref()) == b"body" => in_body = true,
            Ok(Event::Text(ref e)) if in_body => {
                if let Some(t) = decode_text(e) {
                    body.push_str(&t);
                }
            }
            Ok(Event::End(ref e)) if local_name(e.name().as_ref()) == b"body" => in_body = false,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    if body.is_empty() {
        IncomingStanza::Unknown
    } else {
        IncomingStanza::GroupChatMessage { from, body }
    }
}

pub(super) fn decode_text(text: &BytesText<'_>) -> Option<String> {
    let raw = text.xml_content(XmlVersion::default()).ok()?;
    quick_xml::escape::unescape(&raw)
        .ok()
        .map(std::borrow::Cow::into_owned)
}

pub(super) fn attr(e: &BytesStart<'_>, key: &[u8]) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| local_name(a.key.as_ref()) == key)
        .and_then(|a| {
            a.normalized_value(XmlVersion::default())
                .ok()
                .map(std::borrow::Cow::into_owned)
        })
}

pub(super) fn local_name(full: &[u8]) -> &[u8] {
    full.rsplit(|&b| b == b':').next().unwrap_or(full)
}
