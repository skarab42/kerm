//! Streaming `quick-xml` parser for MUC `<presence>` stanzas and Jitsi `<SourceInfo>` payloads.

use quick_xml::{
    NsReader,
    events::{BytesStart, Event},
    name::{Namespace, ResolveResult},
};

use super::{IncomingStanza, append_text_event, attr, local_name};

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
    /// Whether the MUC marked this stanza as self-presence (status code 110).
    pub is_self_presence: bool,
    /// Raised-hand state from `<jitsi_participant_raisedHand>`.
    pub raised_hand: Option<bool>,
    /// Optional MUC role from `<item role="..."/>`.
    pub role: Option<String>,
}

pub(super) fn parse_presence(root: &BytesStart<'_>, raw: &str) -> IncomingStanza {
    let mut stanza = PresenceStanza {
        from: attr(root, b"from").unwrap_or_default(),
        presence_type: attr(root, b"type"),
        nick: None,
        audio_muted: None,
        video_muted: None,
        is_self_presence: false,
        raised_hand: None,
        role: None,
    };

    let mut reader = NsReader::from_str(raw);
    let mut buf = Vec::new();
    let mut current_tag = Vec::new();
    let mut current_text = String::new();

    loop {
        match reader.read_resolved_event_into(&mut buf) {
            Ok((namespace, Event::Start(ref e))) => {
                current_tag = local_name(e.name().as_ref()).to_vec();
                current_text.clear();
                apply_presence_attributes(&namespace, e, &mut stanza);
            }
            Ok((namespace, Event::Empty(ref e))) => {
                apply_presence_attributes(&namespace, e, &mut stanza);
            }
            Ok((_, ref ev @ (Event::Text(_) | Event::CData(_) | Event::GeneralRef(_))))
                if !current_tag.is_empty() =>
            {
                append_text_event(&mut current_text, ev);
            }
            Ok((_, Event::End(_))) => {
                apply_presence_text(&current_tag, &current_text, &mut stanza);
                current_tag.clear();
                current_text.clear();
            }
            Ok((_, Event::Eof)) => break,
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

fn apply_presence_attributes(
    namespace: &ResolveResult<'_>,
    element: &BytesStart<'_>,
    stanza: &mut PresenceStanza,
) {
    match element.local_name().as_ref() {
        b"item" => stanza.role = attr(element, b"role"),
        b"status"
            if *namespace
                == ResolveResult::Bound(Namespace(b"http://jabber.org/protocol/muc#user"))
                && attr(element, b"code").as_deref() == Some("110") =>
        {
            stanza.is_self_presence = true;
        }
        _ => {}
    }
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
