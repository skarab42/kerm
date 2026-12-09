//! Streaming `quick-xml` parser for incoming XMPP/MUC/Jingle stanzas.

mod iq;
mod jingle;

use quick_xml::{
    Reader, XmlVersion,
    events::{BytesRef, BytesStart, Event},
};

use crate::{
    event::ExtDiscoService,
    jingle::{JingleOffer, JingleSourceUpdate},
};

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
    /// Incoming Jingle `source-add` stanza from Jicofo.
    JingleSourceAdd {
        /// Originating IQ sender JID.
        from: String,
        /// Originating IQ ID to acknowledge.
        iq_id: String,
        /// Added sources payload.
        update: JingleSourceUpdate,
    },
    /// Incoming Jingle `source-remove` stanza from Jicofo.
    JingleSourceRemove {
        /// Originating IQ sender JID.
        from: String,
        /// Originating IQ ID to acknowledge.
        iq_id: String,
        /// Removed sources payload.
        update: JingleSourceUpdate,
    },
    /// Incoming Jingle `session-terminate` stanza from Jicofo.
    JingleTerminate {
        /// Originating IQ sender JID.
        from: String,
        /// Originating IQ ID to acknowledge.
        iq_id: String,
        /// Terminated Jingle session ID.
        sid: String,
    },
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
            Ok(Event::Eof) => return IncomingStanza::Unknown,
            Err(err) => {
                tracing::debug!(error = %err, "malformed XMPP stanza XML");
                return IncomingStanza::Unknown;
            }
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
    let mut mechanism = String::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e) | Event::Empty(ref e)) => match local_name(e.name().as_ref()) {
                b"mechanism" => {
                    in_mechanism = true;
                    mechanism.clear();
                }
                b"bind" => has_bind = true,
                _ => {}
            },
            Ok(ref ev @ (Event::Text(_) | Event::CData(_) | Event::GeneralRef(_)))
                if in_mechanism =>
            {
                append_text_event(&mut mechanism, ev);
            }
            Ok(Event::End(ref e)) if local_name(e.name().as_ref()) == b"mechanism" => {
                if mechanism.trim() == "ANONYMOUS" {
                    has_anonymous = true;
                }
                in_mechanism = false;
                mechanism.clear();
            }
            Ok(Event::Eof) => break,
            Err(err) => {
                tracing::debug!(error = %err, "malformed XMPP stream features XML");
                break;
            }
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
    let mut current_text = String::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                current_tag = local_name(e.name().as_ref()).to_vec();
                current_text.clear();
                if current_tag == b"item" {
                    stanza.role = attr(e, b"role");
                }
            }
            Ok(Event::Empty(ref e)) => {
                if local_name(e.name().as_ref()) == b"item" {
                    stanza.role = attr(e, b"role");
                }
            }
            Ok(ref ev @ (Event::Text(_) | Event::CData(_) | Event::GeneralRef(_)))
                if !current_tag.is_empty() =>
            {
                append_text_event(&mut current_text, ev);
            }
            Ok(Event::End(_)) => {
                apply_presence_text(&current_tag, &current_text, &mut stanza);
                current_tag.clear();
                current_text.clear();
            }
            Ok(Event::Eof) => break,
            Err(err) => {
                tracing::debug!(error = %err, "malformed XMPP presence XML");
                break;
            }
            _ => {}
        }
        buf.clear();
    }

    IncomingStanza::Presence(stanza)
}

fn apply_presence_text(tag: &[u8], text: &str, stanza: &mut PresenceStanza) {
    let val = text.trim();
    match tag {
        b"nick" if !val.is_empty() => stanza.nick = Some(val.to_owned()),
        b"audiomuted" if !val.is_empty() => stanza.audio_muted = Some(val == "true"),
        b"videomuted" if !val.is_empty() => stanza.video_muted = Some(val == "true"),
        b"SourceInfo" | b"sourceinfo" if !val.is_empty() => apply_source_info(val, stanza),
        b"jitsi_participant_raisedHand" if !val.is_empty() => {
            stanza.raised_hand = Some(val != "0" && val != "false");
        }
        _ => {}
    }
}

/// Parses Jitsi `<SourceInfo>` JSON (`{"<ep>-v0":{"muted":false,"videoType":"camera"},...}`).
fn apply_source_info(raw_json: &str, stanza: &mut PresenceStanza) {
    let map = match serde_json::from_str::<serde_json::Value>(raw_json) {
        Ok(serde_json::Value::Object(map)) => map,
        Ok(_) => return,
        Err(err) => {
            tracing::debug!(error = %err, "malformed Jitsi <SourceInfo> JSON");
            return;
        }
    };
    let mut any_video_seen = false;
    let mut any_video_unmuted = false;
    for (name, val) in &map {
        let Some(muted) = val.get("muted").and_then(serde_json::Value::as_bool) else {
            continue;
        };
        let is_video =
            val.get("videoType").is_some() || name.contains("-v") || name.contains("-video");
        if is_video {
            any_video_seen = true;
            if !muted {
                any_video_unmuted = true;
            }
        } else if (name.contains("-a") || name.contains("-audio")) && stanza.audio_muted.is_none() {
            stanza.audio_muted = Some(muted);
        }
    }
    if any_video_seen {
        stanza.video_muted = Some(!any_video_unmuted);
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
            Ok(ref ev @ (Event::Text(_) | Event::CData(_) | Event::GeneralRef(_))) if in_body => {
                append_text_event(&mut body, ev);
            }
            Ok(Event::End(ref e)) if local_name(e.name().as_ref()) == b"body" => in_body = false,
            Ok(Event::Eof) => break,
            Err(err) => {
                tracing::debug!(error = %err, "malformed XMPP groupchat message XML");
                break;
            }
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

pub(super) fn append_text_event(target: &mut String, event: &Event<'_>) {
    match event {
        Event::Text(e) => {
            if let Ok(text) = e.xml_content(XmlVersion::default()) {
                target.push_str(&text);
            }
        }
        Event::CData(e) => {
            if let Ok(text) = e.xml_content(XmlVersion::default()) {
                target.push_str(&text);
            }
        }
        Event::GeneralRef(e) => append_general_ref(target, e),
        _ => {}
    }
}

fn append_general_ref(target: &mut String, entity: &BytesRef<'_>) {
    if let Ok(Some(ch)) = entity.resolve_char_ref() {
        target.push(ch);
    } else if let Ok(name) = entity.decode()
        && let Some(resolved) = quick_xml::escape::resolve_xml_entity(&name)
    {
        target.push_str(resolved);
    }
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
