//! RFC 7395 XMPP SASL ANONYMOUS + Resource Bind + Jicofo conference allocation + MUC join.

use futures_util::StreamExt;
use tokio::{sync::mpsc, time::timeout};
use tokio_tungstenite::tungstenite::{self, Message};
use tracing::warn;

use super::{
    MeetSessionConfig, SessionState, WsStream, close_xmpp_transport, handle_stanza,
    send_graceful_disconnect, send_text,
};
use crate::{
    MediaFlags, MeetCommand, MeetEvent, MeetRtError, RoomJoinFailure,
    xml::{
        IncomingStanza, build_bind_iq, build_conference_iq, build_extdisco_iq, build_muc_presence,
        build_sasl_anonymous, build_stream_open, parse_stanza,
    },
};

pub(super) async fn perform_handshake(
    ws: &mut WsStream,
    config: &MeetSessionConfig,
    event_tx: &mpsc::Sender<MeetEvent>,
    cmd_rx: &mut mpsc::Receiver<MeetCommand>,
    state: &mut SessionState,
) -> Result<Option<Vec<MeetCommand>>, MeetRtError> {
    if !authenticate_sasl(ws, config).await? {
        return Ok(None);
    }
    let Some(jid) = bind_resource(ws, config).await? else {
        return Ok(None);
    };
    state.local_full_jid = jid;

    // Request TURN/STUN services asynchronously (response handled in main pump).
    send_text(ws, &build_extdisco_iq("ext_1", &config.xmpp_domain)).await?;

    if !allocate_conference(ws, config, event_tx, state).await? {
        return Ok(None);
    }

    let occupant = config.occupant_jid();
    let join = build_muc_presence(
        &occupant,
        config.display_name.as_str(),
        MediaFlags::default(),
        true,
    );
    send_text(ws, &join).await?;
    timeout(
        config.handshake_timeout,
        await_room_entry(ws, config, event_tx, cmd_rx, state),
    )
    .await
    .map_err(|_| RoomJoinFailure::TimedOut)?
}

async fn await_room_entry(
    ws: &mut WsStream,
    config: &MeetSessionConfig,
    event_tx: &mpsc::Sender<MeetEvent>,
    cmd_rx: &mut mpsc::Receiver<MeetCommand>,
    state: &mut SessionState,
) -> Result<Option<Vec<MeetCommand>>, MeetRtError> {
    let room = config.room_jid();
    let occupant = config.occupant_jid();
    let mut pending_commands = Vec::new();
    loop {
        let stanza = tokio::select! {
            biased;
            () = event_tx.closed() => return Ok(None),
            command = cmd_rx.recv() => {
                match command {
                    Some(MeetCommand::Disconnect) | None => {
                        send_graceful_disconnect(ws, config).await;
                        return Ok(None);
                    }
                    Some(cmd) if state.apply_media_command(&cmd) => {}
                    Some(cmd) if pending_commands.len() < cmd_rx.max_capacity() => {
                        pending_commands.push(cmd);
                    }
                    Some(_) => warn!("Meet command queue is full while waiting for room admission"),
                }
                continue;
            }
            frame = ws.next() => handle_handshake_frame(ws, frame).await?,
        };
        let Some(stanza) = stanza else {
            return Ok(None);
        };
        let confirmed = confirms_room_entry(&stanza, &room, &occupant)?;
        handle_stanza(ws, event_tx, state, stanza).await?;
        if confirmed {
            return Ok(Some(pending_commands));
        }
    }
}

fn confirms_room_entry(
    stanza: &IncomingStanza,
    room: &str,
    occupant: &str,
) -> Result<bool, RoomJoinFailure> {
    match stanza {
        IncomingStanza::Presence(presence)
            if presence.presence_type.as_deref() == Some("error")
                && (presence.from == occupant || presence.from == room) =>
        {
            Err(RoomJoinFailure::Rejected)
        }
        IncomingStanza::Presence(presence) => Ok(presence.from == occupant
            && presence.presence_type.is_none()
            && presence.is_self_presence),
        _ => Ok(false),
    }
}

async fn authenticate_sasl(
    ws: &mut WsStream,
    config: &MeetSessionConfig,
) -> Result<bool, MeetRtError> {
    send_text(ws, &build_stream_open(&config.xmpp_domain)).await?;
    while let Some(stanza) = recv_stanza(ws, config.handshake_timeout).await? {
        match stanza {
            IncomingStanza::StreamFeatures { has_anonymous, .. } => {
                if !has_anonymous {
                    return Err(MeetRtError::Protocol(
                        "server did not advertise SASL ANONYMOUS".to_owned(),
                    ));
                }
                send_text(ws, &build_sasl_anonymous()).await?;
            }
            IncomingStanza::SaslSuccess => return Ok(true),
            IncomingStanza::SaslFailure => {
                return Err(MeetRtError::Protocol(
                    "SASL authentication failed".to_owned(),
                ));
            }
            IncomingStanza::Error(msg) => return Err(MeetRtError::Protocol(msg)),
            _ => {}
        }
    }
    Ok(false)
}

async fn bind_resource(
    ws: &mut WsStream,
    config: &MeetSessionConfig,
) -> Result<Option<String>, MeetRtError> {
    send_text(ws, &build_stream_open(&config.xmpp_domain)).await?;
    while let Some(stanza) = recv_stanza(ws, config.handshake_timeout).await? {
        match stanza {
            IncomingStanza::StreamFeatures { has_bind: true, .. } => {
                send_text(ws, &build_bind_iq("bind_1")).await?;
            }
            IncomingStanza::BindResult { jid } => return Ok(Some(jid)),
            IncomingStanza::Error(msg) => return Err(MeetRtError::Protocol(msg)),
            _ => {}
        }
    }
    Ok(None)
}

async fn allocate_conference(
    ws: &mut WsStream,
    config: &MeetSessionConfig,
    event_tx: &mpsc::Sender<MeetEvent>,
    state: &mut SessionState,
) -> Result<bool, MeetRtError> {
    let iq = build_conference_iq("conf_1", &config.focus_jid, &config.room_jid());
    send_text(ws, &iq).await?;
    while let Some(stanza) = recv_stanza(ws, config.handshake_timeout).await? {
        match stanza {
            IncomingStanza::ConferenceReady { ready: true } => return Ok(true),
            IncomingStanza::ConferenceReady { ready: false } => {
                return Err(MeetRtError::Protocol(
                    "conference focus reported ready=false".to_owned(),
                ));
            }
            IncomingStanza::Error(msg) => return Err(MeetRtError::Protocol(msg)),
            stanza => handle_stanza(ws, event_tx, state, stanza).await?,
        }
    }
    Ok(false)
}

async fn recv_stanza(
    ws: &mut WsStream,
    limit: std::time::Duration,
) -> Result<Option<IncomingStanza>, MeetRtError> {
    let frame = timeout(limit, ws.next())
        .await
        .map_err(|_| MeetRtError::HandshakeTimeout)?;
    handle_handshake_frame(ws, frame).await
}

async fn handle_handshake_frame(
    ws: &mut WsStream,
    frame: Option<Result<Message, tungstenite::Error>>,
) -> Result<Option<IncomingStanza>, MeetRtError> {
    match frame {
        Some(Ok(Message::Text(text))) => {
            let stanza = parse_stanza(&text);
            if matches!(stanza, IncomingStanza::StreamClose) {
                close_xmpp_transport(ws).await;
                return Ok(None);
            }
            Ok(Some(stanza))
        }
        Some(Ok(Message::Ping(payload))) => {
            futures_util::SinkExt::send(ws, Message::Pong(payload))
                .await
                .map_err(|err| MeetRtError::WebSocket(err.to_string()))?;
            Ok(Some(IncomingStanza::Unknown))
        }
        Some(Ok(Message::Close(_))) | None => Err(MeetRtError::Protocol(
            "WebSocket closed during handshake".to_owned(),
        )),
        Some(Err(err)) => Err(MeetRtError::WebSocket(err.to_string())),
        Some(Ok(_)) => Ok(Some(IncomingStanza::Unknown)),
    }
}
