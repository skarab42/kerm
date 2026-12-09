//! IQ stanza parsers: resource bind, XEP-0215 `extdisco`, `disco#info`, ping, and Jingle dispatch.

use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};

use super::{IncomingStanza, append_text_event, attr, jingle::parse_jingle_iq, local_name};
use crate::event::ExtDiscoService;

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
    if iq_type == "set" && raw.contains("urn:xmpp:jingle:1") {
        return parse_jingle_iq(from, id, raw);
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
            Ok(Event::Eof) => break,
            Err(err) => {
                tracing::warn!(error = %err, "malformed XMPP extdisco IQ XML");
                break;
            }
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

fn extract_element_text(raw: &str, target: &[u8]) -> Option<String> {
    let mut reader = Reader::from_str(raw);
    let mut buf = Vec::new();
    let mut active = false;
    let mut text = String::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) if local_name(e.name().as_ref()) == target => {
                active = true;
                text.clear();
            }
            Ok(ref ev @ (Event::Text(_) | Event::CData(_) | Event::GeneralRef(_))) if active => {
                append_text_event(&mut text, ev);
            }
            Ok(Event::End(ref e)) if local_name(e.name().as_ref()) == target => {
                let trimmed = text.trim();
                if active && !trimmed.is_empty() {
                    return Some(trimmed.to_owned());
                }
                active = false;
                text.clear();
            }
            Ok(Event::Eof) => return None,
            Err(err) => {
                tracing::debug!(error = %err, "malformed XML while extracting IQ element text");
                return None;
            }
            _ => {}
        }
        buf.clear();
    }
}
