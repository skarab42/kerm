//! SDP answer → Jingle `session-accept` translation.

use kerm_meet_rt::{
    JingleAnswer, JingleCandidate, JingleContent, JingleFingerprint, JingleHeaderExt, JingleOffer,
    JinglePayloadType, JingleSctpMap, JingleSource, JingleTransport,
};
use str0m::change::SdpAnswer;

use crate::error::MeetMediaError;

/// Translates a `str0m` [`SdpAnswer`] back into a [`JingleAnswer`] ready for `session-accept`.
///
/// # Errors
/// Returns [`MeetMediaError::Sdp`] if the answer SDP contains no media sections.
pub fn sdp_answer_to_jingle(
    offer: &JingleOffer,
    answer: &SdpAnswer,
    responder_jid: &str,
) -> Result<JingleAnswer, MeetMediaError> {
    let raw = answer.to_sdp_string();
    let mut bundle_group = Vec::new();
    let mut contents = Vec::new();
    let mut current: Option<JingleContent> = None;

    for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(group) = line.strip_prefix("a=group:BUNDLE ") {
            bundle_group = group.split_whitespace().map(str::to_owned).collect();
        } else if let Some(m_line) = line.strip_prefix("m=") {
            if let Some(c) = current.take() {
                contents.push(c);
            }
            current = Some(start_content_from_mline(m_line, contents.len(), offer));
        } else if let Some(c) = current.as_mut() {
            apply_sdp_attr_line(line, c);
        }
    }
    if let Some(c) = current.take() {
        contents.push(c);
    }
    if contents.is_empty() {
        return Err(MeetMediaError::Sdp(
            "str0m produced empty SDP answer".to_owned(),
        ));
    }

    Ok(JingleAnswer {
        to: offer.from.clone(),
        sid: offer.sid.clone(),
        initiator: offer.initiator.clone(),
        responder: responder_jid.to_owned(),
        bundle_group,
        contents,
    })
}

fn start_content_from_mline(m_line: &str, idx: usize, offer: &JingleOffer) -> JingleContent {
    let media_raw = m_line.split_whitespace().next().unwrap_or("");
    let media = media_raw.to_owned();
    let fallback_name = offer
        .contents
        .get(idx)
        .map_or_else(|| media_raw.to_owned(), |c| c.name.clone());
    JingleContent {
        name: fallback_name,
        creator: "initiator".to_owned(),
        senders: "both".to_owned(),
        media,
        rtcp_mux: false,
        payload_types: Vec::new(),
        header_exts: Vec::new(),
        sources: Vec::new(),
        transport: JingleTransport::default(),
    }
}

fn apply_sdp_attr_line(line: &str, c: &mut JingleContent) {
    if apply_sdp_transport_attr(line, c) {
        return;
    }
    if let Some(mid) = line.strip_prefix("a=mid:") {
        mid.clone_into(&mut c.name);
    } else if line == "a=rtcp-mux" {
        c.rtcp_mux = true;
    } else if matches!(
        line,
        "a=sendonly" | "a=recvonly" | "a=inactive" | "a=sendrecv"
    ) {
        sdp_dir_to_senders(line).clone_into(&mut c.senders);
    } else {
        apply_sdp_rtp_attr(line, c);
    }
}

fn apply_sdp_transport_attr(line: &str, c: &mut JingleContent) -> bool {
    if let Some(ufrag) = line.strip_prefix("a=ice-ufrag:") {
        ufrag.clone_into(&mut c.transport.ufrag);
    } else if let Some(pwd) = line.strip_prefix("a=ice-pwd:") {
        pwd.clone_into(&mut c.transport.pwd);
    } else if let Some(fp) = line.strip_prefix("a=fingerprint:") {
        parse_sdp_fingerprint(fp, &mut c.transport);
    } else if let Some(setup) = line.strip_prefix("a=setup:") {
        if let Some(fp) = c.transport.fingerprint.as_mut() {
            setup.clone_into(&mut fp.setup);
        } else {
            c.transport.fingerprint = Some(JingleFingerprint {
                hash: String::new(),
                setup: setup.to_owned(),
                value: String::new(),
            });
        }
    } else if let Some(cand) = line.strip_prefix("a=candidate:") {
        if let Some(parsed) = parse_sdp_candidate(cand) {
            c.transport.candidates.push(parsed);
        }
    } else if let Some(port) = line.strip_prefix("a=sctp-port:") {
        if let Ok(p) = port.parse::<u16>() {
            c.transport.sctpmap = Some(JingleSctpMap {
                port: p,
                protocol: "webrtc-datachannel".to_owned(),
                streams: Some(1024),
            });
        }
    } else {
        return false;
    }
    true
}

fn apply_sdp_rtp_attr(line: &str, c: &mut JingleContent) {
    if let Some(rtpmap) = line.strip_prefix("a=rtpmap:") {
        if let Some(pt) = parse_sdp_rtpmap(rtpmap) {
            c.payload_types.push(pt);
        }
    } else if let Some(fmtp) = line.strip_prefix("a=fmtp:") {
        apply_sdp_fmtp(fmtp, &mut c.payload_types);
    } else if let Some(fb) = line.strip_prefix("a=rtcp-fb:") {
        apply_sdp_rtcp_fb(fb, &mut c.payload_types);
    } else if let Some(ext) = line.strip_prefix("a=extmap:") {
        if let Some(parsed) = parse_sdp_extmap(ext) {
            c.header_exts.push(parsed);
        }
    } else if let Some(ssrc_line) = line.strip_prefix("a=ssrc:") {
        apply_sdp_ssrc(ssrc_line, &mut c.sources);
    }
}

fn sdp_dir_to_senders(line: &str) -> &'static str {
    match line {
        "a=sendonly" => "responder",
        "a=recvonly" => "initiator",
        "a=inactive" => "none",
        _ => "both",
    }
}

fn parse_sdp_fingerprint(raw: &str, tr: &mut JingleTransport) {
    if let Some((hash, val)) = raw.split_once(' ') {
        let setup = tr
            .fingerprint
            .as_ref()
            .map_or_else(|| "active".to_owned(), |f| f.setup.clone());
        tr.fingerprint = Some(JingleFingerprint {
            hash: hash.to_owned(),
            setup,
            value: val.trim().to_owned(),
        });
    }
}

fn parse_sdp_candidate(raw: &str) -> Option<JingleCandidate> {
    let parts: Vec<&str> = raw.split_whitespace().collect();
    if parts.len() < 8 {
        return None;
    }
    let mut cand = JingleCandidate {
        foundation: parts[0].to_owned(),
        component: parts[1].parse().ok()?,
        protocol: parts[2].to_ascii_lowercase(),
        priority: parts[3].parse().ok()?,
        ip: parts[4].to_owned(),
        port: parts[5].parse().ok()?,
        cand_type: parts[7].to_owned(),
        generation: 0,
        rel_addr: None,
        rel_port: None,
    };
    let mut idx = 8;
    while idx + 1 < parts.len() {
        match parts[idx] {
            "raddr" => cand.rel_addr = Some(parts[idx + 1].to_owned()),
            "rport" => cand.rel_port = parts[idx + 1].parse().ok(),
            "generation" => cand.generation = parts[idx + 1].parse().unwrap_or(0),
            _ => {}
        }
        idx += 2;
    }
    Some(cand)
}

fn parse_sdp_rtpmap(raw: &str) -> Option<JinglePayloadType> {
    let (id_str, codec) = raw.split_once(' ')?;
    let id = id_str.parse::<u8>().ok()?;
    let mut parts = codec.split('/');
    let name = parts.next()?.to_owned();
    let clockrate = parts.next()?.parse::<u32>().ok()?;
    let channels = parts.next().and_then(|c| c.parse::<u8>().ok());
    Some(JinglePayloadType {
        id,
        name,
        clockrate,
        channels,
        parameters: Vec::new(),
        rtcp_fb: Vec::new(),
    })
}

fn apply_sdp_fmtp(raw: &str, pts: &mut [JinglePayloadType]) {
    let Some((id_str, params)) = raw.split_once(' ') else {
        return;
    };
    let Ok(id) = id_str.parse::<u8>() else {
        return;
    };
    if let Some(pt) = pts.iter_mut().find(|p| p.id == id) {
        for pair in params.split(';') {
            if let Some((k, v)) = pair.trim().split_once('=') {
                pt.parameters
                    .push((k.trim().to_owned(), v.trim().to_owned()));
            }
        }
    }
}

fn apply_sdp_rtcp_fb(raw: &str, pts: &mut [JinglePayloadType]) {
    let mut parts = raw.split_whitespace();
    let Some(id) = parts.next().and_then(|s| s.parse::<u8>().ok()) else {
        return;
    };
    let Some(fb_type) = parts.next() else {
        return;
    };
    let subtype = parts.next().map(str::to_owned);
    if let Some(pt) = pts.iter_mut().find(|p| p.id == id) {
        pt.rtcp_fb.push((fb_type.to_owned(), subtype));
    }
}

fn parse_sdp_extmap(raw: &str) -> Option<JingleHeaderExt> {
    let (id_part, uri) = raw.split_once(' ')?;
    let id = id_part.split('/').next()?.parse::<u8>().ok()?;
    Some(JingleHeaderExt {
        id,
        uri: uri.trim().to_owned(),
    })
}

fn apply_sdp_ssrc(raw: &str, sources: &mut Vec<JingleSource>) {
    let Some((ssrc_str, attr)) = raw.split_once(' ') else {
        return;
    };
    let Ok(ssrc) = ssrc_str.parse::<u32>() else {
        return;
    };
    let entry = if let Some(existing) = sources.iter_mut().find(|s| s.ssrc == ssrc) {
        existing
    } else {
        sources.push(JingleSource {
            ssrc,
            cname: None,
            msid: None,
            endpoint_id: None,
        });
        let Some(last) = sources.last_mut() else {
            return;
        };
        last
    };
    if let Some(cname) = attr.strip_prefix("cname:") {
        entry.cname = Some(cname.to_owned());
    } else if let Some(msid) = attr.strip_prefix("msid:") {
        entry.msid = Some(msid.to_owned());
    }
}
