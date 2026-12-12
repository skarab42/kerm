//! RFC 7395 XMPP SASL ANONYMOUS + Resource Bind + Jicofo conference allocation + MUC join.

use futures_util::StreamExt;
use tokio::{sync::mpsc, time::timeout};
use tokio_tungstenite::tungstenite::{self, Message};
use tracing::{debug, warn};

use super::{
    BIND_IQ_ID, CONF_IQ_ID, EXTDISCO_IQ_ID, MeetSessionConfig, SessionState, WsStream,
    close_xmpp_transport, handle_stanza, send_graceful_disconnect, send_text,
};
use crate::{
    MediaFlags, MeetCommand, MeetEvent, MeetRtError, RoomJoinFailure,
    xml::{
        IncomingStanza, build_bind_iq, build_conference_iq, build_extdisco_iq, build_muc_presence,
        build_sasl_anonymous, build_stream_open, parse_stanza,
    },
};

struct HandshakeSession<'a> {
    ws: &'a mut WsStream,
    config: &'a MeetSessionConfig,
    event_tx: &'a mpsc::Sender<MeetEvent>,
    cmd_rx: &'a mut mpsc::Receiver<MeetCommand>,
    state: &'a mut SessionState,
    pending_commands: Vec<MeetCommand>,
}

impl HandshakeSession<'_> {
    async fn await_extdisco(&mut self) -> Result<bool, MeetRtError> {
        if self.state.extdisco_settled {
            return Ok(true);
        }
        let limit = self
            .config
            .extdisco_timeout
            .min(self.config.handshake_timeout);
        if limit.is_zero() {
            debug!("optional TURN/STUN discovery timed out; continuing room join");
            return Ok(true);
        }
        timeout(limit, self.wait_extdisco_loop())
            .await
            .unwrap_or_else(|_| {
                debug!("optional TURN/STUN discovery timed out; continuing room join");
                Ok(true)
            })
    }

    async fn wait_extdisco_loop(&mut self) -> Result<bool, MeetRtError> {
        while !self.state.extdisco_settled {
            let Some(stanza) = self.next_stanza(false).await? else {
                return Ok(false);
            };
            if let IncomingStanza::Error(msg) = stanza {
                return Err(MeetRtError::Protocol(msg));
            }
            handle_stanza(self.ws, self.event_tx, self.state, stanza).await?;
        }
        Ok(true)
    }

    async fn await_room_entry(&mut self) -> Result<bool, MeetRtError> {
        let room = self.config.room_jid();
        let occupant = self.config.occupant_jid();
        while let Some(stanza) = self.next_stanza(true).await? {
            let confirmed = confirms_room_entry(&stanza, &room, &occupant)?;
            handle_stanza(self.ws, self.event_tx, self.state, stanza).await?;
            if confirmed {
                return Ok(true);
            }
        }
        Ok(false)
    }

    async fn next_stanza(
        &mut self,
        leave_muc_on_disconnect: bool,
    ) -> Result<Option<IncomingStanza>, MeetRtError> {
        loop {
            let stanza = tokio::select! {
                biased;
                () = self.event_tx.closed() => return Ok(None),
                command = self.cmd_rx.recv() => {
                    if !self.handle_pending_command(command, leave_muc_on_disconnect).await {
                        return Ok(None);
                    }
                    continue;
                }
                frame = self.ws.next() => handle_handshake_frame(self.ws, frame).await?,
            };
            return Ok(stanza);
        }
    }

    async fn handle_pending_command(
        &mut self,
        command: Option<MeetCommand>,
        leave_muc: bool,
    ) -> bool {
        match command {
            Some(MeetCommand::Disconnect) | None => {
                if leave_muc {
                    send_graceful_disconnect(self.ws, self.config).await;
                } else {
                    close_xmpp_transport(self.ws).await;
                }
                return false;
            }
            Some(cmd) if self.state.apply_media_command(&cmd) => {}
            Some(cmd) if self.pending_commands.len() < self.cmd_rx.max_capacity() => {
                self.pending_commands.push(cmd);
            }
            Some(_) => warn!("Meet command queue is full while waiting for room admission"),
        }
        true
    }
}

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

    // Request TURN/STUN services asynchronously; bounded wait runs after conference allocation.
    send_text(ws, &build_extdisco_iq(EXTDISCO_IQ_ID, &config.xmpp_domain)).await?;

    if !allocate_conference(ws, config, event_tx, state).await? {
        return Ok(None);
    }

    let mut session = HandshakeSession {
        ws,
        config,
        event_tx,
        cmd_rx,
        state,
        pending_commands: Vec::new(),
    };
    if !session.await_extdisco().await? {
        return Ok(None);
    }

    let occupant = session.config.occupant_jid();
    let join = build_muc_presence(
        &occupant,
        session.config.display_name.as_str(),
        MediaFlags::default(),
        true,
    );
    send_text(session.ws, &join).await?;
    let entered = timeout(session.config.handshake_timeout, session.await_room_entry())
        .await
        .map_err(|_| RoomJoinFailure::TimedOut)??;
    Ok(entered.then_some(session.pending_commands))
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
                send_text(ws, &build_bind_iq(BIND_IQ_ID)).await?;
            }
            IncomingStanza::BindResult { jid } => return Ok(Some(jid)),
            IncomingStanza::Error(msg) => return Err(MeetRtError::Protocol(msg)),
            IncomingStanza::IqError { id, message } if id == BIND_IQ_ID => {
                return Err(MeetRtError::Protocol(message));
            }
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
    let iq = build_conference_iq(CONF_IQ_ID, &config.focus_jid, &config.room_jid());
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
            IncomingStanza::IqError { id, message } if id == CONF_IQ_ID => {
                return Err(MeetRtError::Protocol(message));
            }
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
