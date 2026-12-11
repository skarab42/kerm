//! Deterministic Jingle ↔ SDP translator (XEP-0167/0176/0320/0338/0339) for `str0m`.

mod answer;

use std::fmt::Write as _;

use kerm_meet_rt::{JingleContent, JingleOffer, JingleSource, JingleTransport};
use str0m::change::SdpOffer;

pub use self::answer::sdp_answer_to_jingle;
use crate::error::MeetMediaError;

/// Translates an incoming Jicofo [`JingleOffer`] into a `str0m` [`SdpOffer`].
///
/// # Errors
/// Returns [`MeetMediaError::Sdp`] if any interpolated field contains control characters
/// (such as `\r`/`\n`) or if the resulting SDP cannot be parsed by `str0m`.
pub fn jingle_offer_to_sdp(offer: &JingleOffer) -> Result<SdpOffer, MeetMediaError> {
    validate_offer(offer)?;

    let mut sdp = String::from(
        "v=0\r\n\
         o=- 0 2 IN IP4 127.0.0.1\r\n\
         s=-\r\n\
         t=0 0\r\n",
    );
    if !offer.bundle_group.is_empty() {
        push_fmt(
            &mut sdp,
            format_args!("a=group:BUNDLE {}\r\n", offer.bundle_group.join(" ")),
        );
    }
    sdp.push_str("a=msid-semantic: WMS *\r\n");

    for content in &offer.contents {
        write_sdp_media_section(&mut sdp, content);
    }

    SdpOffer::from_sdp_string(&sdp)
        .map_err(|err| MeetMediaError::Sdp(format!("invalid SDP from Jingle offer: {err}")))
}

fn validate_sdp_token(field: &str, value: &str) -> Result<(), MeetMediaError> {
    if value.chars().any(char::is_control) {
        return Err(MeetMediaError::Sdp(format!(
            "illegal control character in SDP field '{field}'"
        )));
    }
    Ok(())
}

fn validate_offer(offer: &JingleOffer) -> Result<(), MeetMediaError> {
    for mid in &offer.bundle_group {
        validate_sdp_token("bundle_group", mid)?;
    }
    for content in &offer.contents {
        validate_content(content)?;
    }
    Ok(())
}

fn validate_content(c: &JingleContent) -> Result<(), MeetMediaError> {
    validate_sdp_token("content.name", &c.name)?;
    validate_sdp_token("content.media", &c.media)?;
    validate_transport(&c.transport)?;
    validate_payloads(c)?;
    validate_sources(&c.sources)
}

fn validate_transport(tr: &JingleTransport) -> Result<(), MeetMediaError> {
    validate_sdp_token("transport.ufrag", &tr.ufrag)?;
    validate_sdp_token("transport.pwd", &tr.pwd)?;
    if let Some(fp) = &tr.fingerprint {
        validate_sdp_token("fingerprint.hash", &fp.hash)?;
        validate_sdp_token("fingerprint.setup", &fp.setup)?;
        validate_sdp_token("fingerprint.value", &fp.value)?;
    }
    for cand in &tr.candidates {
        validate_sdp_token("candidate.foundation", &cand.foundation)?;
        validate_sdp_token("candidate.protocol", &cand.protocol)?;
        validate_sdp_token("candidate.ip", &cand.ip)?;
        validate_sdp_token("candidate.type", &cand.cand_type)?;
        if let Some(raddr) = &cand.rel_addr {
            validate_sdp_token("candidate.rel_addr", raddr)?;
        }
    }
    Ok(())
}

fn validate_payloads(c: &JingleContent) -> Result<(), MeetMediaError> {
    for pt in &c.payload_types {
        validate_sdp_token("payload_type.name", &pt.name)?;
        for (k, v) in &pt.parameters {
            validate_sdp_token("payload_type.param.name", k)?;
            validate_sdp_token("payload_type.param.value", v)?;
        }
        for (fb_type, subtype) in &pt.rtcp_fb {
            validate_sdp_token("rtcp_fb.type", fb_type)?;
            if let Some(sub) = subtype {
                validate_sdp_token("rtcp_fb.subtype", sub)?;
            }
        }
    }
    for ext in &c.header_exts {
        validate_sdp_token("header_ext.uri", &ext.uri)?;
    }
    Ok(())
}

fn validate_sources(sources: &[JingleSource]) -> Result<(), MeetMediaError> {
    for src in sources {
        if let Some(cname) = &src.cname {
            validate_sdp_token("source.cname", cname)?;
        }
        if let Some(msid) = &src.msid {
            validate_sdp_token("source.msid", msid)?;
        }
    }
    Ok(())
}

fn write_sdp_media_section(sdp: &mut String, c: &JingleContent) {
    if c.is_data() {
        write_sdp_data_section(sdp, c);
        return;
    }
    let pts: Vec<String> = c.payload_types.iter().map(|pt| pt.id.to_string()).collect();
    let pt_list = if pts.is_empty() {
        "111".to_owned()
    } else {
        pts.join(" ")
    };
    push_fmt(
        sdp,
        format_args!(
            "m={} 9 UDP/TLS/RTP/SAVPF {pt_list}\r\n",
            c.effective_media()
        ),
    );
    sdp.push_str("c=IN IP4 0.0.0.0\r\n");
    push_fmt(sdp, format_args!("a=mid:{}\r\n", c.name));
    push_fmt(
        sdp,
        format_args!("a={}\r\n", senders_to_sdp_dir(&c.senders)),
    );
    if c.rtcp_mux {
        sdp.push_str("a=rtcp-mux\r\n");
    }
    write_sdp_transport(sdp, &c.transport);
    write_sdp_payloads(sdp, c);
    write_sdp_sources(sdp, &c.sources);
}

fn write_sdp_data_section(sdp: &mut String, c: &JingleContent) {
    let port = c.transport.sctpmap.as_ref().map_or(5000, |s| s.port);
    sdp.push_str("m=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\n");
    sdp.push_str("c=IN IP4 0.0.0.0\r\n");
    push_fmt(sdp, format_args!("a=mid:{}\r\n", c.name));
    push_fmt(sdp, format_args!("a=sctp-port:{port}\r\n"));
    write_sdp_transport(sdp, &c.transport);
}

fn write_sdp_transport(sdp: &mut String, tr: &JingleTransport) {
    if !tr.ufrag.is_empty() {
        push_fmt(sdp, format_args!("a=ice-ufrag:{}\r\n", tr.ufrag));
    }
    if !tr.pwd.is_empty() {
        push_fmt(sdp, format_args!("a=ice-pwd:{}\r\n", tr.pwd));
    }
    if let Some(fp) = &tr.fingerprint {
        push_fmt(
            sdp,
            format_args!("a=fingerprint:{} {}\r\n", fp.hash, fp.value),
        );
        push_fmt(sdp, format_args!("a=setup:{}\r\n", fp.setup));
    }
    for cand in &tr.candidates {
        push_fmt(
            sdp,
            format_args!(
                "a=candidate:{} {} {} {} {} {} typ {}",
                cand.foundation,
                cand.component,
                cand.protocol,
                cand.priority,
                cand.ip,
                cand.port,
                cand.cand_type
            ),
        );
        if let (Some(raddr), Some(rport)) = (&cand.rel_addr, cand.rel_port) {
            push_fmt(sdp, format_args!(" raddr {raddr} rport {rport}"));
        }
        push_fmt(sdp, format_args!(" generation {}\r\n", cand.generation));
    }
}

fn write_sdp_payloads(sdp: &mut String, c: &JingleContent) {
    for pt in &c.payload_types {
        if let Some(ch) = pt.channels {
            push_fmt(
                sdp,
                format_args!("a=rtpmap:{} {}/{}/{ch}\r\n", pt.id, pt.name, pt.clockrate),
            );
        } else {
            push_fmt(
                sdp,
                format_args!("a=rtpmap:{} {}/{}\r\n", pt.id, pt.name, pt.clockrate),
            );
        }
        if !pt.parameters.is_empty() {
            let fmtp = pt
                .parameters
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(";");
            push_fmt(sdp, format_args!("a=fmtp:{} {fmtp}\r\n", pt.id));
        }
        for (fb_type, subtype) in &pt.rtcp_fb {
            if let Some(sub) = subtype {
                push_fmt(sdp, format_args!("a=rtcp-fb:{} {fb_type} {sub}\r\n", pt.id));
            } else {
                push_fmt(sdp, format_args!("a=rtcp-fb:{} {fb_type}\r\n", pt.id));
            }
        }
    }
    for ext in &c.header_exts {
        push_fmt(sdp, format_args!("a=extmap:{} {}\r\n", ext.id, ext.uri));
    }
}

fn write_sdp_sources(sdp: &mut String, sources: &[JingleSource]) {
    for src in sources {
        if let Some(cname) = &src.cname {
            push_fmt(sdp, format_args!("a=ssrc:{} cname:{cname}\r\n", src.ssrc));
        }
        if let Some(msid) = &src.msid {
            push_fmt(sdp, format_args!("a=ssrc:{} msid:{msid}\r\n", src.ssrc));
        }
    }
}

fn push_fmt(out: &mut String, args: std::fmt::Arguments<'_>) {
    if let Err(err) = out.write_fmt(args) {
        tracing::error!(error = %err, "in-memory SDP formatting failed");
    }
}

fn senders_to_sdp_dir(senders: &str) -> &'static str {
    match senders {
        "initiator" => "sendonly",
        "responder" => "recvonly",
        "none" => "inactive",
        _ => "sendrecv",
    }
}
