//! Streaming `quick-xml` parser for Jingle `session-initiate`, `source-add`, `source-remove`, and `session-terminate`.

mod json_sources;

use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};

use super::{IncomingStanza, append_text_event, attr, local_name};
use crate::jingle::{
    JingleCandidate, JingleContent, JingleFingerprint, JingleHeaderExt, JingleOffer,
    JinglePayloadType, JingleSctpMap, JingleSource, JingleSourceContent, JingleSourceUpdate,
    JingleTransport,
};

#[derive(Default)]
struct JingleParser {
    action: String,
    sid: String,
    initiator: String,
    bundle_group: Vec<String>,
    contents: Vec<JingleContent>,
    in_group: bool,
    in_fingerprint: bool,
    in_json_message: bool,
    json_buf: String,
    current_content: Option<JingleContent>,
    current_pt: Option<JinglePayloadType>,
    current_source: Option<JingleSource>,
}

pub(super) fn parse_jingle_iq(from: String, iq_id: String, raw: &str) -> IncomingStanza {
    let mut reader = Reader::from_str(raw);
    let mut buf = Vec::new();
    let mut state = JingleParser::default();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => state.on_start(e, false),
            Ok(Event::Empty(ref e)) => state.on_start(e, true),
            Ok(ref ev @ (Event::Text(_) | Event::CData(_) | Event::GeneralRef(_))) => {
                if state.in_fingerprint
                    && let Some(fp) = state.current_fingerprint_mut()
                {
                    append_text_event(&mut fp.value, ev);
                } else if state.in_json_message {
                    append_text_event(&mut state.json_buf, ev);
                }
            }
            Ok(Event::End(ref e)) => state.on_end(local_name(e.name().as_ref())),
            Ok(Event::Eof) => break,
            Err(err) => {
                tracing::warn!(error = %err, "malformed Jingle IQ XML");
                break;
            }
            _ => {}
        }
        buf.clear();
    }
    state.finish(from, iq_id)
}

impl JingleParser {
    fn on_start(&mut self, e: &BytesStart<'_>, is_empty: bool) {
        let qname = e.name();
        let name = local_name(qname.as_ref());
        match name {
            b"jingle" => self.on_jingle(e),
            b"group" => {
                self.in_group = !is_empty && attr(e, b"semantics").as_deref() == Some("BUNDLE");
            }
            b"content" if self.in_group => {
                if let Some(cname) = attr(e, b"name") {
                    self.bundle_group.push(cname);
                }
            }
            b"content" => self.on_content(e),
            b"description" => {
                if let Some(c) = self.current_content.as_mut() {
                    c.media = attr(e, b"media").unwrap_or_default();
                }
            }
            b"rtcp-mux" => {
                if let Some(c) = self.current_content.as_mut() {
                    c.rtcp_mux = true;
                }
            }
            b"payload-type" => self.on_payload_type(e, is_empty),
            b"parameter" => self.on_parameter(e),
            b"rtcp-fb" => self.on_rtcp_fb(e),
            b"rtp-hdrext" => self.on_hdrext(e),
            b"source" => self.on_source(e, is_empty),
            b"ssrc-info" => self.on_ssrc_info(e),
            b"transport" => self.on_transport(e),
            b"candidate" => self.on_candidate(e),
            b"fingerprint" => self.on_fingerprint(e, is_empty),
            b"sctpmap" => self.on_sctpmap(e),
            b"web-socket" => {
                if let (Some(c), Some(url)) = (self.current_content.as_mut(), attr(e, b"url")) {
                    c.transport.colibri_ws_url = Some(url);
                }
            }
            b"json-message" if !is_empty => {
                self.in_json_message = true;
                self.json_buf.clear();
            }
            _ => {}
        }
    }

    fn on_end(&mut self, name: &[u8]) {
        match name {
            b"group" => self.in_group = false,
            b"fingerprint" => {
                self.in_fingerprint = false;
                if let Some(fp) = self.current_fingerprint_mut() {
                    fp.value = fp.value.trim().to_owned();
                }
            }
            b"payload-type" => {
                if let (Some(pt), Some(c)) = (self.current_pt.take(), self.current_content.as_mut())
                {
                    c.payload_types.push(pt);
                }
            }
            b"source" => {
                if let (Some(src), Some(c)) =
                    (self.current_source.take(), self.current_content.as_mut())
                {
                    c.sources.push(src);
                }
            }
            b"content" if !self.in_group => {
                if let Some(c) = self.current_content.take() {
                    self.contents.push(c);
                }
            }
            b"json-message" => {
                self.in_json_message = false;
                json_sources::apply_json_sources(&self.json_buf, &mut self.contents);
                self.json_buf.clear();
            }
            _ => {}
        }
    }

    fn current_fingerprint_mut(&mut self) -> Option<&mut JingleFingerprint> {
        let content = self.current_content.as_mut()?;
        content.transport.fingerprint.as_mut()
    }

    fn on_jingle(&mut self, e: &BytesStart<'_>) {
        self.action = attr(e, b"action").unwrap_or_default();
        self.sid = attr(e, b"sid").unwrap_or_default();
        self.initiator = attr(e, b"initiator").unwrap_or_default();
    }

    fn on_content(&mut self, e: &BytesStart<'_>) {
        self.current_content = Some(JingleContent {
            name: attr(e, b"name").unwrap_or_default(),
            creator: attr(e, b"creator").unwrap_or_else(|| "initiator".to_owned()),
            senders: attr(e, b"senders").unwrap_or_else(|| "both".to_owned()),
            media: String::new(),
            rtcp_mux: false,
            payload_types: Vec::new(),
            header_exts: Vec::new(),
            sources: Vec::new(),
            transport: JingleTransport::default(),
        });
    }

    fn on_payload_type(&mut self, e: &BytesStart<'_>, is_empty: bool) {
        let Some(id) = attr(e, b"id").and_then(|v| v.parse::<u8>().ok()) else {
            return;
        };
        let Some(name) = attr(e, b"name") else {
            return;
        };
        let pt = JinglePayloadType {
            id,
            name,
            clockrate: attr(e, b"clockrate")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(0),
            channels: attr(e, b"channels").and_then(|v| v.parse::<u8>().ok()),
            parameters: Vec::new(),
            rtcp_fb: Vec::new(),
        };
        if is_empty {
            if let Some(c) = self.current_content.as_mut() {
                c.payload_types.push(pt);
            }
        } else {
            self.current_pt = Some(pt);
        }
    }

    fn on_parameter(&mut self, e: &BytesStart<'_>) {
        let (Some(name), Some(value)) = (attr(e, b"name"), attr(e, b"value")) else {
            return;
        };
        if let Some(pt) = self.current_pt.as_mut() {
            pt.parameters.push((name, value));
        } else if let Some(src) = self.current_source.as_mut() {
            match name.as_str() {
                "cname" => src.cname = Some(value),
                "msid" => src.msid = Some(value),
                _ => {}
            }
        }
    }

    fn on_rtcp_fb(&mut self, e: &BytesStart<'_>) {
        if let (Some(pt), Some(fb_type)) = (self.current_pt.as_mut(), attr(e, b"type")) {
            pt.rtcp_fb.push((fb_type, attr(e, b"subtype")));
        }
    }

    fn on_hdrext(&mut self, e: &BytesStart<'_>) {
        if let (Some(c), Some(id), Some(uri)) = (
            self.current_content.as_mut(),
            attr(e, b"id").and_then(|v| v.parse::<u8>().ok()),
            attr(e, b"uri"),
        ) {
            c.header_exts.push(JingleHeaderExt { id, uri });
        }
    }

    fn on_source(&mut self, e: &BytesStart<'_>, is_empty: bool) {
        let Some(ssrc) = attr(e, b"ssrc").and_then(|v| v.parse::<u32>().ok()) else {
            return;
        };
        let entry = JingleSource {
            ssrc,
            cname: None,
            msid: None,
            endpoint_id: None,
        };
        if is_empty {
            if let Some(c) = self.current_content.as_mut() {
                c.sources.push(entry);
            }
        } else {
            self.current_source = Some(entry);
        }
    }

    fn on_ssrc_info(&mut self, e: &BytesStart<'_>) {
        if let (Some(src), Some(owner)) = (self.current_source.as_mut(), attr(e, b"owner")) {
            let ep = owner
                .rsplit_once('/')
                .map_or(owner.as_str(), |(_, res)| res);
            if !ep.is_empty() {
                src.endpoint_id = Some(ep.to_owned());
            }
        }
    }

    fn on_transport(&mut self, e: &BytesStart<'_>) {
        if let Some(c) = self.current_content.as_mut() {
            if let Some(ufrag) = attr(e, b"ufrag") {
                c.transport.ufrag = ufrag;
            }
            if let Some(pwd) = attr(e, b"pwd") {
                c.transport.pwd = pwd;
            }
        }
    }

    fn on_candidate(&mut self, e: &BytesStart<'_>) {
        let (Some(c), Some(ip), Some(port)) = (
            self.current_content.as_mut(),
            attr(e, b"ip"),
            attr(e, b"port").and_then(|v| v.parse::<u16>().ok()),
        ) else {
            return;
        };
        c.transport.candidates.push(JingleCandidate {
            foundation: attr(e, b"foundation").unwrap_or_else(|| "1".to_owned()),
            component: attr(e, b"component")
                .and_then(|v| v.parse::<u8>().ok())
                .unwrap_or(1),
            protocol: attr(e, b"protocol").unwrap_or_else(|| "udp".to_owned()),
            priority: attr(e, b"priority")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(2_130_706_431),
            ip,
            port,
            cand_type: attr(e, b"type").unwrap_or_else(|| "host".to_owned()),
            generation: attr(e, b"generation")
                .and_then(|v| v.parse::<u8>().ok())
                .unwrap_or(0),
            rel_addr: attr(e, b"rel-addr"),
            rel_port: attr(e, b"rel-port").and_then(|v| v.parse::<u16>().ok()),
        });
    }

    fn on_fingerprint(&mut self, e: &BytesStart<'_>, is_empty: bool) {
        if let Some(c) = self.current_content.as_mut() {
            c.transport.fingerprint = Some(JingleFingerprint {
                hash: attr(e, b"hash").unwrap_or_else(|| "sha-256".to_owned()),
                setup: attr(e, b"setup").unwrap_or_else(|| "actpass".to_owned()),
                value: String::new(),
            });
            self.in_fingerprint = !is_empty;
        }
    }

    fn on_sctpmap(&mut self, e: &BytesStart<'_>) {
        if let (Some(c), Some(port)) = (
            self.current_content.as_mut(),
            attr(e, b"number").and_then(|v| v.parse::<u16>().ok()),
        ) {
            c.transport.sctpmap = Some(JingleSctpMap {
                port,
                protocol: attr(e, b"protocol").unwrap_or_else(|| "webrtc-datachannel".to_owned()),
                streams: attr(e, b"streams").and_then(|v| v.parse::<u32>().ok()),
            });
        }
    }

    fn finish(mut self, from: String, iq_id: String) -> IncomingStanza {
        if let Some(c) = self.current_content.take() {
            self.contents.push(c);
        }
        if self.sid.is_empty() {
            return IncomingStanza::Unknown;
        }
        match self.action.as_str() {
            "session-initiate" => IncomingStanza::JingleOffer(JingleOffer {
                iq_id,
                from,
                sid: self.sid,
                initiator: self.initiator,
                bundle_group: self.bundle_group,
                contents: self.contents,
            }),
            "source-add" => IncomingStanza::JingleSourceAdd {
                from,
                iq_id,
                update: collect_source_update(self.sid, self.contents),
            },
            "source-remove" => IncomingStanza::JingleSourceRemove {
                from,
                iq_id,
                update: collect_source_update(self.sid, self.contents),
            },
            "session-terminate" => IncomingStanza::JingleTerminate {
                from,
                iq_id,
                sid: self.sid,
            },
            _ => IncomingStanza::Unknown,
        }
    }
}

fn collect_source_update(sid: String, contents: Vec<JingleContent>) -> JingleSourceUpdate {
    let contents = contents
        .into_iter()
        .filter(|c| !c.sources.is_empty())
        .map(|c| {
            let media = if c.media.is_empty() { c.name } else { c.media };
            JingleSourceContent {
                media,
                sources: c.sources,
            }
        })
        .collect();
    JingleSourceUpdate { sid, contents }
}
