//! Streaming `quick-xml` parser for client-to-server XMPP-over-WebSocket stanzas.

use quick_xml::{
    Reader, XmlVersion,
    escape::resolve_xml_entity,
    events::{BytesStart, Event},
};

use super::{ClientPresence, ClientStanza, DEFAULT_DOMAIN, ns};

/// Parses a single client-to-server XMPP WebSocket text frame.
pub(crate) fn parse_client_stanza(xml: &str) -> ClientStanza {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref start) | Event::Empty(ref start)) => {
                return classify_root(start, xml);
            }
            Ok(Event::Eof) => return ClientStanza::Unknown,
            Err(err) => {
                tracing::debug!(error = %err, "ignoring malformed client XMPP stanza");
                return ClientStanza::Unknown;
            }
            _ => {}
        }
        buf.clear();
    }
}

fn classify_root(root: &BytesStart<'_>, xml: &str) -> ClientStanza {
    match strip_prefix(root.name().as_ref()) {
        b"open" => ClientStanza::StreamOpen {
            to: read_attr(root, b"to").unwrap_or_else(|| DEFAULT_DOMAIN.to_owned()),
        },
        b"close" => ClientStanza::StreamClose,
        b"auth" => ClientStanza::SaslAuth,
        b"iq" => parse_iq(root, xml),
        b"presence" => ClientStanza::Presence(parse_presence(root, xml)),
        b"message" => parse_message(root, xml),
        _ => ClientStanza::Unknown,
    }
}

fn parse_iq(root: &BytesStart<'_>, xml: &str) -> ClientStanza {
    let id = read_attr(root, b"id").unwrap_or_default();
    let to = read_attr(root, b"to").unwrap_or_else(|| DEFAULT_DOMAIN.to_owned());
    if xml.contains(ns::BIND) {
        return ClientStanza::BindIq { id };
    }
    if xml.contains(ns::EXTDISCO) {
        return ClientStanza::ExtDiscoIq { id, to };
    }
    if xml.contains(ns::FOCUS) {
        let room_jid = find_child_attr(xml, b"conference", b"room").unwrap_or_default();
        return ClientStanza::ConferenceIq {
            id,
            to,
            room: room_jid,
        };
    }
    if xml.contains(ns::PING) {
        return ClientStanza::PingIq { id, to };
    }
    ClientStanza::Unknown
}

fn parse_presence(root: &BytesStart<'_>, xml: &str) -> ClientPresence {
    let mut parsed = ClientPresence {
        to: read_attr(root, b"to").unwrap_or_default(),
        presence_type: read_attr(root, b"type"),
        nick: None,
        audio_muted: None,
        video_muted: None,
        raised_hand: false,
    };
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut tag = Vec::new();
    let mut value = String::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref start)) => {
                tag = strip_prefix(start.name().as_ref()).to_vec();
                value.clear();
            }
            Ok(Event::End(_)) => {
                apply_presence_field(&tag, value.trim(), &mut parsed);
                tag.clear();
                value.clear();
            }
            Ok(Event::Eof) => break,
            Ok(other) if !tag.is_empty() => push_xml_text(&mut value, &other),
            Ok(_) => {}
            Err(err) => {
                tracing::debug!(error = %err, "malformed client MUC presence XML");
                break;
            }
        }
        buf.clear();
    }
    parsed
}

fn apply_presence_field(tag: &[u8], val: &str, out: &mut ClientPresence) {
    if val.is_empty() {
        return;
    }
    match tag {
        b"nick" => out.nick = Some(val.to_owned()),
        b"audiomuted" => out.audio_muted = Some(val == "true"),
        b"videomuted" => out.video_muted = Some(val == "true"),
        b"jitsi_participant_raisedHand" => out.raised_hand = val != "0" && val != "false",
        _ => {}
    }
}

fn parse_message(root: &BytesStart<'_>, xml: &str) -> ClientStanza {
    if read_attr(root, b"type").as_deref() != Some("groupchat") {
        return ClientStanza::Unknown;
    }
    let to = read_attr(root, b"to").unwrap_or_default();
    let body = extract_body_text(xml);
    if body.is_empty() {
        ClientStanza::Unknown
    } else {
        ClientStanza::GroupChat { to, body }
    }
}

fn extract_body_text(xml: &str) -> String {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut inside_body = false;
    let mut body = String::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref s)) if strip_prefix(s.name().as_ref()) == b"body" => {
                inside_body = true;
            }
            Ok(Event::End(ref e)) if strip_prefix(e.name().as_ref()) == b"body" => {
                inside_body = false;
            }
            Ok(Event::Eof) => break,
            Ok(other) if inside_body => push_xml_text(&mut body, &other),
            Ok(_) => {}
            Err(err) => {
                tracing::debug!(error = %err, "malformed client groupchat message XML");
                break;
            }
        }
        buf.clear();
    }
    body
}

fn find_child_attr(xml: &str, element: &[u8], key: &[u8]) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref s) | Event::Empty(ref s))
                if strip_prefix(s.name().as_ref()) == element =>
            {
                return read_attr(s, key);
            }
            Ok(Event::Eof) => return None,
            Ok(_) => {}
            Err(err) => {
                tracing::debug!(error = %err, "malformed client IQ child XML");
                return None;
            }
        }
        buf.clear();
    }
}

fn read_attr(element: &BytesStart<'_>, key: &[u8]) -> Option<String> {
    for attr in element.attributes().flatten() {
        if strip_prefix(attr.key.as_ref()) == key {
            return attr
                .normalized_value(XmlVersion::default())
                .ok()
                .map(std::borrow::Cow::into_owned);
        }
    }
    None
}

fn push_xml_text(dst: &mut String, event: &Event<'_>) {
    match event {
        Event::Text(raw) => {
            if let Ok(decoded) = raw.xml_content(XmlVersion::default()) {
                dst.push_str(&decoded);
            }
        }
        Event::CData(raw) => {
            if let Ok(decoded) = raw.xml_content(XmlVersion::default()) {
                dst.push_str(&decoded);
            }
        }
        Event::GeneralRef(raw) => {
            if let Ok(Some(ch)) = raw.resolve_char_ref() {
                dst.push(ch);
            } else if let Ok(name) = raw.decode()
                && let Some(entity) = resolve_xml_entity(&name)
            {
                dst.push_str(entity);
            }
        }
        _ => {}
    }
}

fn strip_prefix(name: &[u8]) -> &[u8] {
    name.rsplit(|&byte| byte == b':').next().unwrap_or(name)
}
