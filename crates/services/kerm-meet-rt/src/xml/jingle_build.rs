//! XML-escaped builders for Jingle `session-accept` and IQ acknowledgement stanzas.

use std::fmt::Write as _;

use quick_xml::escape::escape;

use crate::jingle::{
    JingleAnswer, JingleCandidate, JingleContent, JinglePayloadType, JingleSource, JingleTransport,
};

fn push_fmt(out: &mut String, args: std::fmt::Arguments<'_>) {
    if let Err(err) = out.write_fmt(args) {
        tracing::error!(error = %err, "in-memory Jingle XML formatting failed");
    }
}

/// Builds an XMPP `<iq type="result"/>` acknowledging a Jingle `set` IQ.
#[must_use]
pub fn build_iq_result(to: &str, id: &str) -> String {
    let to = escape(to);
    let id = escape(id);
    format!(r#"<iq to="{to}" id="{id}" type="result" xmlns="jabber:client"/>"#)
}

/// Builds a Jingle `session-accept` IQ stanza from a [`JingleAnswer`].
#[must_use]
pub fn build_jingle_session_accept(id: &str, answer: &JingleAnswer) -> String {
    let id = escape(id);
    let to = escape(&answer.to);
    let sid = escape(&answer.sid);
    let initiator = escape(&answer.initiator);
    let responder = escape(&answer.responder);

    let mut out = format!(
        r#"<iq to="{to}" id="{id}" type="set" xmlns="jabber:client"><jingle action="session-accept" initiator="{initiator}" responder="{responder}" sid="{sid}" xmlns="urn:xmpp:jingle:1">"#
    );
    for content in &answer.contents {
        write_content(&mut out, content);
    }
    if !answer.bundle_group.is_empty() {
        out.push_str(r#"<group semantics="BUNDLE" xmlns="urn:xmpp:jingle:apps:grouping:0">"#);
        for name in &answer.bundle_group {
            let name = escape(name);
            push_fmt(&mut out, format_args!(r#"<content name="{name}"/>"#));
        }
        out.push_str("</group>");
    }
    out.push_str("</jingle></iq>");
    out
}

fn write_content(out: &mut String, content: &JingleContent) {
    let name = escape(&content.name);
    let creator = escape(&content.creator);
    let senders = escape(&content.senders);
    push_fmt(
        out,
        format_args!(r#"<content creator="{creator}" name="{name}" senders="{senders}">"#),
    );
    if !content.media.is_empty() {
        let media = escape(&content.media);
        push_fmt(
            out,
            format_args!(r#"<description media="{media}" xmlns="urn:xmpp:jingle:apps:rtp:1">"#),
        );
        for pt in &content.payload_types {
            write_payload_type(out, pt);
        }
        for ext in &content.header_exts {
            let uri = escape(&ext.uri);
            push_fmt(
                out,
                format_args!(
                    r#"<rtp-hdrext id="{}" uri="{uri}" xmlns="urn:xmpp:jingle:apps:rtp:rtp-hdrext:0"/>"#,
                    ext.id
                ),
            );
        }
        if content.rtcp_mux {
            out.push_str("<rtcp-mux/>");
        }
        for src in &content.sources {
            write_source(out, src);
        }
        out.push_str("</description>");
    }
    write_transport(out, &content.transport);
    out.push_str("</content>");
}

fn write_payload_type(out: &mut String, pt: &JinglePayloadType) {
    let name = escape(&pt.name);
    push_fmt(
        out,
        format_args!(
            r#"<payload-type id="{}" name="{name}" clockrate="{}""#,
            pt.id, pt.clockrate
        ),
    );
    if let Some(ch) = pt.channels {
        push_fmt(out, format_args!(r#" channels="{ch}""#));
    }
    if pt.parameters.is_empty() && pt.rtcp_fb.is_empty() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    for (k, v) in &pt.parameters {
        let k = escape(k);
        let v = escape(v);
        push_fmt(out, format_args!(r#"<parameter name="{k}" value="{v}"/>"#));
    }
    for (fb_type, subtype) in &pt.rtcp_fb {
        let fb_type = escape(fb_type);
        if let Some(sub) = subtype {
            let sub = escape(sub);
            push_fmt(
                out,
                format_args!(
                    r#"<rtcp-fb type="{fb_type}" subtype="{sub}" xmlns="urn:xmpp:jingle:apps:rtp:rtcp-fb:0"/>"#
                ),
            );
        } else {
            push_fmt(
                out,
                format_args!(
                    r#"<rtcp-fb type="{fb_type}" xmlns="urn:xmpp:jingle:apps:rtp:rtcp-fb:0"/>"#
                ),
            );
        }
    }
    out.push_str("</payload-type>");
}

fn write_source(out: &mut String, src: &JingleSource) {
    push_fmt(
        out,
        format_args!(
            r#"<source ssrc="{}" xmlns="urn:xmpp:jingle:apps:rtp:ssma:0">"#,
            src.ssrc
        ),
    );
    if let Some(cname) = &src.cname {
        let cname = escape(cname);
        push_fmt(
            out,
            format_args!(r#"<parameter name="cname" value="{cname}"/>"#),
        );
    }
    if let Some(msid) = &src.msid {
        let msid = escape(msid);
        push_fmt(
            out,
            format_args!(r#"<parameter name="msid" value="{msid}"/>"#),
        );
    }
    out.push_str("</source>");
}

fn write_transport(out: &mut String, tr: &JingleTransport) {
    let ufrag = escape(&tr.ufrag);
    let pwd = escape(&tr.pwd);
    push_fmt(
        out,
        format_args!(
            r#"<transport pwd="{pwd}" ufrag="{ufrag}" xmlns="urn:xmpp:jingle:transports:ice-udp:1">"#
        ),
    );
    for cand in &tr.candidates {
        write_candidate(out, cand);
    }
    if let Some(fp) = &tr.fingerprint {
        let hash = escape(&fp.hash);
        let setup = escape(&fp.setup);
        let value = escape(&fp.value);
        push_fmt(
            out,
            format_args!(
                r#"<fingerprint hash="{hash}" setup="{setup}" xmlns="urn:xmpp:jingle:apps:dtls:0">{value}</fingerprint>"#
            ),
        );
    }
    if let Some(sctp) = &tr.sctpmap {
        let proto = escape(&sctp.protocol);
        push_fmt(
            out,
            format_args!(r#"<sctpmap number="{}" protocol="{proto}""#, sctp.port),
        );
        if let Some(streams) = sctp.streams {
            push_fmt(out, format_args!(r#" streams="{streams}""#));
        }
        out.push_str(r#" xmlns="urn:xmpp:jingle:transports:dtls-sctp:1"/>"#);
    }
    out.push_str("</transport>");
}

fn write_candidate(out: &mut String, c: &JingleCandidate) {
    let foundation = escape(&c.foundation);
    let proto = escape(&c.protocol);
    let ip = escape(&c.ip);
    let ctype = escape(&c.cand_type);
    push_fmt(
        out,
        format_args!(
            r#"<candidate component="{}" foundation="{foundation}" generation="{}" ip="{ip}" port="{}" priority="{}" protocol="{proto}" type="{ctype}""#,
            c.component, c.generation, c.port, c.priority
        ),
    );
    if let Some(rel_addr) = &c.rel_addr {
        let rel_addr = escape(rel_addr);
        push_fmt(out, format_args!(r#" rel-addr="{rel_addr}""#));
    }
    if let Some(rel_port) = c.rel_port {
        push_fmt(out, format_args!(r#" rel-port="{rel_port}""#));
    }
    out.push_str("/>");
}
