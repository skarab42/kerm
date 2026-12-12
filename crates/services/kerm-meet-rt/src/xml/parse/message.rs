//! Streaming `quick-xml` parser for MUC `<message>` groupchat and error stanzas.

use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};

use super::{IncomingStanza, append_text_event, attr, local_name};

const DEFAULT_MESSAGE_ERROR_REASON: &str = "message rejected";

pub(super) fn parse_message(root: &BytesStart<'_>, raw: &str) -> IncomingStanza {
    match attr(root, b"type").as_deref() {
        Some("groupchat") => parse_groupchat_message(root, raw),
        Some("error") => parse_message_error(raw),
        _ => IncomingStanza::Unknown,
    }
}

fn parse_groupchat_message(root: &BytesStart<'_>, raw: &str) -> IncomingStanza {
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

#[derive(Default)]
struct MessageErrorAcc {
    in_body: bool,
    in_error: bool,
    in_error_text: bool,
    body: String,
    error_text: String,
    condition: Option<String>,
}

impl MessageErrorAcc {
    fn on_start(&mut self, e: &BytesStart<'_>) {
        let raw_name = e.name();
        let name = local_name(raw_name.as_ref());
        if name == b"body" && !self.in_error {
            self.in_body = true;
        } else if name == b"error" {
            self.in_error = true;
        } else if self.in_error {
            if name == b"text" {
                self.in_error_text = true;
            } else {
                self.record_condition(name);
            }
        }
    }

    fn on_empty(&mut self, e: &BytesStart<'_>) {
        if self.in_error {
            let raw_name = e.name();
            let name = local_name(raw_name.as_ref());
            if name != b"text" {
                self.record_condition(name);
            }
        }
    }

    fn record_condition(&mut self, name: &[u8]) {
        if self.condition.is_none()
            && let Ok(tag) = std::str::from_utf8(name)
            && !tag.is_empty()
        {
            self.condition = Some(tag.to_owned());
        }
    }

    fn on_text(&mut self, ev: &Event<'_>) {
        if self.in_body {
            append_text_event(&mut self.body, ev);
        } else if self.in_error_text {
            append_text_event(&mut self.error_text, ev);
        }
    }

    fn on_end(&mut self, name: &[u8]) {
        match local_name(name) {
            b"body" => self.in_body = false,
            b"error" => {
                self.in_error = false;
                self.in_error_text = false;
            }
            b"text" => self.in_error_text = false,
            _ => {}
        }
    }

    fn finish(self) -> IncomingStanza {
        let body = (!self.body.trim().is_empty()).then_some(self.body);
        let error_text = self.error_text.trim();
        let reason = if error_text.is_empty() {
            self.condition
                .unwrap_or_else(|| DEFAULT_MESSAGE_ERROR_REASON.to_owned())
        } else {
            error_text.to_owned()
        };
        IncomingStanza::MessageError { body, reason }
    }
}

fn parse_message_error(raw: &str) -> IncomingStanza {
    let mut reader = Reader::from_str(raw);
    let mut buf = Vec::new();
    let mut acc = MessageErrorAcc::default();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => acc.on_start(e),
            Ok(Event::Empty(ref e)) => acc.on_empty(e),
            Ok(ref ev @ (Event::Text(_) | Event::CData(_) | Event::GeneralRef(_))) => {
                acc.on_text(ev);
            }
            Ok(Event::End(ref e)) => acc.on_end(e.name().as_ref()),
            Ok(Event::Eof) => break,
            Err(err) => {
                tracing::debug!(error = %err, "malformed XMPP message error XML");
                break;
            }
            _ => {}
        }
        buf.clear();
    }

    acc.finish()
}
