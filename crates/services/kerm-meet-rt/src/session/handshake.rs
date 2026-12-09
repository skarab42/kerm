//! RFC 7395 XMPP SASL ANONYMOUS + Resource Bind + Jicofo conference allocation + MUC join.

use futures_util::StreamExt;
use tokio::{sync::mpsc, time::timeout};
use tokio_tungstenite::tungstenite::Message;

use super::{MeetSessionConfig, SessionState, WsStream, handle_stanza, send_text};
use crate::{
    MeetEvent, MeetRtError,
    xml::{
        IncomingStanza, LocalPresence, build_bind_iq, build_conference_iq, build_extdisco_iq,
        build_muc_presence, build_sasl_anonymous, build_stream_open, parse_stanza,
    },
};

pub(super) async fn perform_handshake(
    ws: &mut WsStream,
    config: &MeetSessionConfig,
    event_tx: &mpsc::Sender<MeetEvent>,
    state: &mut SessionState,
) -> Result<(), MeetRtError> {
    authenticate_sasl(ws, config).await?;
    state.local_full_jid = bind_resource(ws, config).await?;

    // Request TURN/STUN services asynchronously (response handled in main pump).
    send_text(ws, &build_extdisco_iq("ext_1", &config.xmpp_domain)).await?;

    allocate_conference(ws, config, event_tx, state).await?;

    let join = build_muc_presence(
        &config.room_jid(),
        config.endpoint_id.as_str(),
        config.display_name.as_str(),
        LocalPresence::default(),
        true,
    );
    send_text(ws, &join).await
}

async fn authenticate_sasl(
    ws: &mut WsStream,
    config: &MeetSessionConfig,
) -> Result<(), MeetRtError> {
    send_text(ws, &build_stream_open(&config.xmpp_domain)).await?;
    loop {
        let raw = recv_text(ws, config.handshake_timeout).await?;
        match parse_stanza(&raw) {
            IncomingStanza::StreamFeatures { has_anonymous, .. } => {
                if !has_anonymous {
                    return Err(MeetRtError::Protocol(
                        "server did not advertise SASL ANONYMOUS".to_owned(),
                    ));
                }
                send_text(ws, build_sasl_anonymous()).await?;
            }
            IncomingStanza::SaslSuccess => return Ok(()),
            IncomingStanza::SaslFailure => {
                return Err(MeetRtError::Protocol(
                    "SASL authentication failed".to_owned(),
                ));
            }
            IncomingStanza::Error(msg) => return Err(MeetRtError::Protocol(msg)),
            _ => {}
        }
    }
}

async fn bind_resource(
    ws: &mut WsStream,
    config: &MeetSessionConfig,
) -> Result<String, MeetRtError> {
    send_text(ws, &build_stream_open(&config.xmpp_domain)).await?;
    loop {
        let raw = recv_text(ws, config.handshake_timeout).await?;
        match parse_stanza(&raw) {
            IncomingStanza::StreamFeatures { has_bind: true, .. } => {
                send_text(ws, &build_bind_iq("bind_1")).await?;
            }
            IncomingStanza::BindResult { jid } => return Ok(jid),
            IncomingStanza::Error(msg) => return Err(MeetRtError::Protocol(msg)),
            _ => {}
        }
    }
}

async fn allocate_conference(
    ws: &mut WsStream,
    config: &MeetSessionConfig,
    event_tx: &mpsc::Sender<MeetEvent>,
    state: &mut SessionState,
) -> Result<(), MeetRtError> {
    let iq = build_conference_iq("conf_1", &config.focus_jid, &config.room_jid());
    send_text(ws, &iq).await?;
    loop {
        let raw = recv_text(ws, config.handshake_timeout).await?;
        match parse_stanza(&raw) {
            IncomingStanza::ConferenceReady { ready: true } => return Ok(()),
            IncomingStanza::ConferenceReady { ready: false } => {
                return Err(MeetRtError::Protocol(
                    "conference focus reported ready=false".to_owned(),
                ));
            }
            IncomingStanza::Error(msg) => return Err(MeetRtError::Protocol(msg)),
            _ => handle_stanza(ws, event_tx, state, &raw).await?,
        }
    }
}

async fn recv_text(ws: &mut WsStream, limit: std::time::Duration) -> Result<String, MeetRtError> {
    loop {
        let next = timeout(limit, ws.next())
            .await
            .map_err(|_| MeetRtError::HandshakeTimeout)?;
        match next {
            Some(Ok(Message::Text(text))) => return Ok(text.to_string()),
            Some(Ok(Message::Ping(payload))) => {
                futures_util::SinkExt::send(ws, Message::Pong(payload))
                    .await
                    .map_err(|err| MeetRtError::WebSocket(err.to_string()))?;
            }
            Some(Ok(Message::Close(_))) | None => {
                return Err(MeetRtError::Protocol(
                    "WebSocket closed during handshake".to_owned(),
                ));
            }
            Some(Err(err)) => return Err(MeetRtError::WebSocket(err.to_string())),
            Some(Ok(_)) => {}
        }
    }
}
