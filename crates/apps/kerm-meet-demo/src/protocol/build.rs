//! XML-escaped outbound RFC 7395 XMPP/MUC stanza builders for `kerm-meet-demo`.

use quick_xml::escape::escape;

use super::{PresenceView, ns};

pub(crate) fn build_stream_open(domain: &str, stream_id: &str) -> String {
    let framing = ns::FRAMING;
    format!(
        r#"<open from="{}" id="{}" version="1.0" xmlns="{framing}"/>"#,
        escape(domain),
        escape(stream_id),
    )
}

pub(crate) fn build_stream_close() -> String {
    format!(r#"<close xmlns="{}"/>"#, ns::FRAMING)
}

pub(crate) fn build_stream_features(authenticated: bool) -> String {
    let inner = if authenticated {
        format!(r#"<bind xmlns="{}"/>"#, ns::BIND)
    } else {
        format!(
            r#"<mechanisms xmlns="{}"><mechanism>ANONYMOUS</mechanism></mechanisms>"#,
            ns::SASL
        )
    };
    format!(
        r#"<stream:features xmlns:stream="{}">{inner}</stream:features>"#,
        ns::STREAMS
    )
}

pub(crate) fn build_sasl_success() -> String {
    format!(r#"<success xmlns="{}"/>"#, ns::SASL)
}

fn build_iq_reply(from: Option<&str>, id: &str, body: Option<&str>) -> String {
    let from_attr = from.map_or_else(String::new, |val| format!(r#" from="{}""#, escape(val)));
    let id_esc = escape(id);
    body.map_or_else(
        || {
            format!(
                r#"<iq{from_attr} id="{id_esc}" type="result" xmlns="{}"/>"#,
                ns::CLIENT
            )
        },
        |inner| {
            format!(
                r#"<iq{from_attr} id="{id_esc}" type="result" xmlns="{}">{inner}</iq>"#,
                ns::CLIENT
            )
        },
    )
}

pub(crate) fn build_bind_result(id: &str, full_jid: &str) -> String {
    let inner = format!(
        r#"<bind xmlns="{}"><jid>{}</jid></bind>"#,
        ns::BIND,
        escape(full_jid)
    );
    build_iq_reply(None, id, Some(&inner))
}

pub(crate) fn build_extdisco_result(from: &str, id: &str) -> String {
    let inner = format!(r#"<services xmlns="{}"/>"#, ns::EXTDISCO);
    build_iq_reply(Some(from), id, Some(&inner))
}

pub(crate) fn build_conference_result(from: &str, id: &str, room: &str) -> String {
    let inner = format!(
        r#"<conference xmlns="{}" room="{}" ready="true"/>"#,
        ns::FOCUS,
        escape(room)
    );
    build_iq_reply(Some(from), id, Some(&inner))
}

pub(crate) fn build_iq_result(from: &str, id: &str) -> String {
    build_iq_reply(Some(from), id, None)
}

pub(crate) fn build_presence(room_jid: &str, view: &PresenceView<'_>, is_self: bool) -> String {
    let from = format!("{room_jid}/{}", view.endpoint_id);
    let hand_xml = if view.raised_hand {
        "<jitsi_participant_raisedHand>1</jitsi_participant_raisedHand>"
    } else {
        ""
    };
    let status_xml = if is_self {
        r#"<status code="110"/>"#
    } else {
        ""
    };
    format!(
        r#"<presence from="{}" xmlns="{}"><nick xmlns="{}">{}</nick><audiomuted>{}</audiomuted><videomuted>{}</videomuted>{hand_xml}<x xmlns="{}"><item role="{}"/>{status_xml}</x></presence>"#,
        escape(&from),
        ns::CLIENT,
        ns::NICK,
        escape(view.nick),
        view.audio_muted,
        view.video_muted,
        ns::MUC_USER,
        escape(view.role),
    )
}

pub(crate) fn build_presence_unavailable(room_jid: &str, endpoint_id: &str) -> String {
    let from = format!("{room_jid}/{endpoint_id}");
    format!(
        r#"<presence from="{}" type="unavailable" xmlns="{}"/>"#,
        escape(&from),
        ns::CLIENT,
    )
}

pub(crate) fn build_groupchat_message(
    room_jid: &str,
    sender_endpoint_id: &str,
    body: &str,
) -> String {
    let from = format!("{room_jid}/{sender_endpoint_id}");
    format!(
        r#"<message from="{}" type="groupchat" xmlns="{}"><body>{}</body></message>"#,
        escape(&from),
        ns::CLIENT,
        escape(body),
    )
}
