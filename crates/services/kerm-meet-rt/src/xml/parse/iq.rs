//! IQ stanza parsers: resource bind, XEP-0215 `extdisco`, `disco#info`, ping, and Jingle offers.

use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};

use super::{IncomingStanza, attr, decode_text, local_name};
use crate::event::{ExtDiscoService, JingleContent, JingleOffer};

pub(super) fn parse_iq(root: &BytesStart<'_>, raw: &str) -> IncomingStanza {
    let iq_type = attr(root, b"type").unwrap_or_default();
    let id = attr(root, b"id").unwrap_or_default();
    let from = attr(root, b"from").unwrap_or_default();

    if iq_type == "error" {
        return IncomingStanza::Error(format!("IQ error (id={id})"));
    }
    if iq_type == "get" {
        return parse_iq_get(raw, from, id);
    }
    if iq_type == "set" && raw.contains("session-initiate") {
        return parse_jingle_offer(raw)
            .map_or(IncomingStanza::Unknown, IncomingStanza::JingleOffer);
    }
    if iq_type == "result" {
        return parse_iq_result(raw);
    }
    IncomingStanza::Unknown
}

fn parse_iq_get(raw: &str, from: String, id: String) -> IncomingStanza {
    if raw.contains("http://jabber.org/protocol/disco#info") {
        return IncomingStanza::DiscoInfoQuery { from, id };
    }
    if raw.contains("urn:xmpp:ping") {
        return IncomingStanza::Ping { from, id };
    }
    IncomingStanza::Unknown
}

fn parse_iq_result(raw: &str) -> IncomingStanza {
    if raw.contains("urn:ietf:params:xml:ns:xmpp-bind")
        && let Some(jid) = extract_element_text(raw, b"jid")
    {
        return IncomingStanza::BindResult { jid };
    }
    if raw.contains("urn:xmpp:extdisco:2") {
        return IncomingStanza::ExtDiscoResult(parse_extdisco_services(raw));
    }
    if raw.contains("http://jitsi.org/protocol/focus") {
        let ready = raw.contains("ready='true'") || raw.contains("ready=\"true\"");
        return IncomingStanza::ConferenceReady { ready };
    }
    IncomingStanza::Unknown
}

fn parse_extdisco_services(raw: &str) -> Vec<ExtDiscoService> {
    let mut reader = Reader::from_str(raw);
    let mut buf = Vec::new();
    let mut services = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e) | Event::Empty(ref e))
                if local_name(e.name().as_ref()) == b"service" =>
            {
                if let Some(svc) = build_extdisco_service(e) {
                    services.push(svc);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    services
}

fn build_extdisco_service(e: &BytesStart<'_>) -> Option<ExtDiscoService> {
    let host = attr(e, b"host")?;
    let port = attr(e, b"port").and_then(|p| p.parse::<u16>().ok())?;
    Some(ExtDiscoService {
        service_type: attr(e, b"type").unwrap_or_else(|| "turn".to_owned()),
        host,
        port,
        transport: attr(e, b"transport").unwrap_or_else(|| "udp".to_owned()),
        username: attr(e, b"username"),
        password: attr(e, b"password"),
    })
}

fn parse_jingle_offer(raw: &str) -> Option<JingleOffer> {
    let mut reader = Reader::from_str(raw);
    let mut buf = Vec::new();
    let mut sid = String::new();
    let mut initiator = String::new();
    let mut contents = Vec::new();
    let mut current: Option<JingleContent> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e) | Event::Empty(ref e)) => {
                handle_jingle_start(e, &mut sid, &mut initiator, &mut current);
            }
            Ok(Event::End(ref e)) if local_name(e.name().as_ref()) == b"content" => {
                if let Some(content) = current.take() {
                    contents.push(content);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    if let Some(content) = current.take() {
        contents.push(content);
    }
    if sid.is_empty() {
        None
    } else {
        Some(JingleOffer {
            sid,
            initiator,
            contents,
        })
    }
}

fn handle_jingle_start(
    e: &BytesStart<'_>,
    sid: &mut String,
    initiator: &mut String,
    current: &mut Option<JingleContent>,
) {
    match local_name(e.name().as_ref()) {
        b"jingle" => {
            *sid = attr(e, b"sid").unwrap_or_default();
            *initiator = attr(e, b"initiator").unwrap_or_default();
        }
        b"content" => {
            *current = Some(JingleContent {
                name: attr(e, b"name").unwrap_or_default(),
                media: String::new(),
                codecs: Vec::new(),
                candidate_count: 0,
                dtls_hash: None,
            });
        }
        b"description" => {
            if let Some(c) = current.as_mut() {
                c.media = attr(e, b"media").unwrap_or_default();
            }
        }
        b"payload-type" => {
            if let (Some(c), Some(name)) = (current.as_mut(), attr(e, b"name")) {
                let clock = attr(e, b"clockrate").unwrap_or_default();
                c.codecs.push(format!("{name}/{clock}"));
            }
        }
        b"candidate" => {
            if let Some(c) = current.as_mut() {
                c.candidate_count = c.candidate_count.saturating_add(1);
            }
        }
        b"fingerprint" => {
            if let Some(c) = current.as_mut() {
                c.dtls_hash = attr(e, b"hash");
            }
        }
        _ => {}
    }
}

fn extract_element_text(raw: &str, target: &[u8]) -> Option<String> {
    let mut reader = Reader::from_str(raw);
    let mut buf = Vec::new();
    let mut active = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) if local_name(e.name().as_ref()) == target => active = true,
            Ok(Event::Text(ref e)) if active => {
                return decode_text(e).map(|s| s.trim().to_owned());
            }
            Ok(Event::End(ref e)) if local_name(e.name().as_ref()) == target => active = false,
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
        buf.clear();
    }
}
