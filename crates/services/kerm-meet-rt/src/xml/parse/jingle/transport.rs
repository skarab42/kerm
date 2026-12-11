//! ICE, DTLS fingerprint, and SCTP transport element parsers for Jingle `<transport>` blocks.

use quick_xml::events::BytesStart;

use super::super::attr;
use crate::jingle::{JingleCandidate, JingleFingerprint, JingleSctpMap, JingleTransport};

pub(super) fn apply_transport(transport: &mut JingleTransport, e: &BytesStart<'_>) {
    if let Some(ufrag) = attr(e, b"ufrag") {
        transport.ufrag = ufrag;
    }
    if let Some(pwd) = attr(e, b"pwd") {
        transport.pwd = pwd;
    }
}

pub(super) fn push_candidate(transport: &mut JingleTransport, e: &BytesStart<'_>) {
    let (Some(ip), Some(port)) = (
        attr(e, b"ip"),
        attr(e, b"port").and_then(|v| v.parse::<u16>().ok()),
    ) else {
        return;
    };
    transport.candidates.push(JingleCandidate {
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

pub(super) fn set_fingerprint(transport: &mut JingleTransport, e: &BytesStart<'_>) {
    transport.fingerprint = Some(JingleFingerprint {
        hash: attr(e, b"hash").unwrap_or_else(|| "sha-256".to_owned()),
        setup: attr(e, b"setup").unwrap_or_else(|| "actpass".to_owned()),
        value: String::new(),
    });
}

pub(super) fn set_sctpmap(transport: &mut JingleTransport, e: &BytesStart<'_>) {
    let Some(port) = attr(e, b"number").and_then(|v| v.parse::<u16>().ok()) else {
        return;
    };
    transport.sctpmap = Some(JingleSctpMap {
        port,
        protocol: attr(e, b"protocol").unwrap_or_else(|| "webrtc-datachannel".to_owned()),
        streams: attr(e, b"streams").and_then(|v| v.parse::<u32>().ok()),
    });
}
