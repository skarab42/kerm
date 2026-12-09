//! Async XMPP-over-WebSocket signaling session managing handshake, presence, chat, and Jingle.

mod config;
mod handshake;
mod state;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::{
    connect_async,
    tungstenite::{ClientRequestBuilder, Message},
};
use tracing::{debug, info, warn};

pub use self::config::MeetSessionConfig;
use self::{config::sanitize_connect_error, state::SessionState};
use crate::{
    JingleOffer, JingleSourceUpdate, MeetCommand, MeetEvent, MeetRtError,
    event::ConnectionState,
    validation::build_xmpp_ws_url,
    xml::{
        IncomingStanza, LocalPresence, build_disco_info_result, build_groupchat_message,
        build_iq_result, build_jingle_session_accept, build_muc_leave, build_muc_presence,
        build_ping_iq, build_ping_result, build_stream_close, parse_stanza,
    },
};

type WsStream =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Connects to a room via RFC 7395 XMPP-over-WebSocket and pumps events until disconnected.
pub async fn run_session(
    config: MeetSessionConfig,
    event_tx: mpsc::Sender<MeetEvent>,
    mut cmd_rx: mpsc::Receiver<MeetCommand>,
) {
    if !emit_event(
        &event_tx,
        MeetEvent::ConnectionChanged(ConnectionState::Connecting),
    )
    .await
    {
        return;
    }

    match connect_and_run(&config, &event_tx, &mut cmd_rx).await {
        Ok(()) => info!(
            room = config.room.as_str(),
            "kerm-meet-rt session ended cleanly"
        ),
        Err(err) => {
            warn!(room = config.room.as_str(), error = %err, "kerm-meet-rt session failed");
            let _ = emit_event(&event_tx, MeetEvent::Error(err.to_string())).await;
        }
    }

    let _ = emit_event(
        &event_tx,
        MeetEvent::ConnectionChanged(ConnectionState::Disconnected),
    )
    .await;
}

async fn emit_event(event_tx: &mpsc::Sender<MeetEvent>, event: MeetEvent) -> bool {
    if event_tx.send(event).await.is_err() {
        debug!("Meet event receiver closed");
        return false;
    }
    true
}

async fn connect_and_run(
    config: &MeetSessionConfig,
    event_tx: &mpsc::Sender<MeetEvent>,
    cmd_rx: &mut mpsc::Receiver<MeetCommand>,
) -> Result<(), MeetRtError> {
    ensure_rustls_provider();
    let url = build_xmpp_ws_url(&config.ws_base, &config.room, config.jwt.as_deref())?;
    let uri = url
        .as_str()
        .parse::<tokio_tungstenite::tungstenite::http::Uri>()
        .map_err(|err| {
            MeetRtError::Protocol(format!(
                "invalid WS URI: {}",
                sanitize_connect_error(&err.to_string(), config.jwt.as_deref())
            ))
        })?;
    let request = ClientRequestBuilder::new(uri).with_sub_protocol("xmpp");

    let (mut ws, _) = tokio::time::timeout(config.handshake_timeout, connect_async(request))
        .await
        .map_err(|_| MeetRtError::HandshakeTimeout)?
        .map_err(|err| {
            MeetRtError::WebSocket(sanitize_connect_error(
                &err.to_string(),
                config.jwt.as_deref(),
            ))
        })?;

    let mut state = SessionState::new(config);
    handshake::perform_handshake(&mut ws, config, event_tx, &mut state).await?;

    if !emit_event(
        event_tx,
        MeetEvent::ConnectionChanged(ConnectionState::Connected),
    )
    .await
    {
        return Ok(());
    }
    if !emit_event(
        event_tx,
        MeetEvent::JoinedRoom {
            room: config.room.as_str().to_owned(),
            local_endpoint_id: config.endpoint_id.as_str().to_owned(),
        },
    )
    .await
    {
        return Ok(());
    }

    pump_loop(&mut ws, config, event_tx, cmd_rx, &mut state).await
}

enum PumpSignal {
    EventClosed,
    Command(Option<MeetCommand>),
    Keepalive,
    Message(Option<Result<Message, tokio_tungstenite::tungstenite::Error>>),
}

async fn next_pump_signal(
    ws: &mut WsStream,
    event_tx: &mpsc::Sender<MeetEvent>,
    cmd_rx: &mut mpsc::Receiver<MeetCommand>,
    keepalive: &mut tokio::time::Interval,
) -> PumpSignal {
    tokio::select! {
        biased;
        () = event_tx.closed() => PumpSignal::EventClosed,
        maybe_cmd = cmd_rx.recv() => PumpSignal::Command(maybe_cmd),
        _ = keepalive.tick() => PumpSignal::Keepalive,
        maybe_msg = ws.next() => PumpSignal::Message(maybe_msg),
    }
}

async fn pump_loop(
    ws: &mut WsStream,
    config: &MeetSessionConfig,
    event_tx: &mpsc::Sender<MeetEvent>,
    cmd_rx: &mut mpsc::Receiver<MeetCommand>,
    state: &mut SessionState,
) -> Result<(), MeetRtError> {
    let mut keepalive = tokio::time::interval(config.keepalive_interval);
    keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    keepalive.tick().await;
    let mut ping_seq: u64 = 0;

    loop {
        match next_pump_signal(ws, event_tx, cmd_rx, &mut keepalive).await {
            PumpSignal::EventClosed => {
                debug!("Meet event receiver closed; stopping XMPP pump loop");
                return Ok(());
            }
            PumpSignal::Command(maybe_cmd) => {
                if !handle_cmd_or_disconnect(ws, config, state, maybe_cmd).await? {
                    return Ok(());
                }
            }
            PumpSignal::Keepalive => {
                ping_seq = ping_seq.wrapping_add(1);
                let iq = build_ping_iq(&format!("ping_{ping_seq}"), &config.xmpp_domain);
                send_text(ws, &iq).await?;
            }
            PumpSignal::Message(maybe_msg) => {
                if !handle_ws_message(ws, event_tx, state, maybe_msg).await? {
                    return Ok(());
                }
            }
        }
    }
}

async fn handle_cmd_or_disconnect(
    ws: &mut WsStream,
    config: &MeetSessionConfig,
    state: &mut SessionState,
    maybe_cmd: Option<MeetCommand>,
) -> Result<bool, MeetRtError> {
    match maybe_cmd {
        Some(MeetCommand::Disconnect) | None => {
            send_graceful_disconnect(ws, config).await;
            Ok(false)
        }
        Some(cmd) => {
            handle_command(ws, config, state, cmd).await?;
            Ok(true)
        }
    }
}

async fn send_graceful_disconnect(ws: &mut WsStream, config: &MeetSessionConfig) {
    let leave = build_muc_leave(&config.room_jid(), config.endpoint_id.as_str());
    if let Err(err) = send_text(ws, &leave).await {
        debug!(error = %err, "failed to send MUC leave during disconnect");
    }
    if let Err(err) = send_text(ws, build_stream_close()).await {
        debug!(error = %err, "failed to send XMPP stream close during disconnect");
    }
    if let Err(err) = ws.close(None).await {
        debug!(error = %err, "failed to close XMPP WebSocket during disconnect");
    }
}

async fn handle_ws_message(
    ws: &mut WsStream,
    event_tx: &mpsc::Sender<MeetEvent>,
    state: &mut SessionState,
    maybe_msg: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>,
) -> Result<bool, MeetRtError> {
    match maybe_msg {
        Some(Ok(Message::Text(text))) => handle_stanza(ws, event_tx, state, &text).await?,
        Some(Ok(Message::Ping(payload))) => {
            ws.send(Message::Pong(payload))
                .await
                .map_err(|err| MeetRtError::WebSocket(err.to_string()))?;
        }
        Some(Ok(Message::Close(_))) | None => return Ok(false),
        Some(Err(err)) => return Err(MeetRtError::WebSocket(err.to_string())),
        Some(Ok(_)) => {}
    }
    Ok(true)
}

async fn handle_command(
    ws: &mut WsStream,
    config: &MeetSessionConfig,
    state: &mut SessionState,
    cmd: MeetCommand,
) -> Result<(), MeetRtError> {
    let room_jid = config.room_jid();
    match cmd {
        MeetCommand::SendChat(body) => {
            let trimmed = body.trim();
            if !trimmed.is_empty() {
                send_text(ws, &build_groupchat_message(&room_jid, trimmed)).await?;
            }
        }
        MeetCommand::SetAudioMuted(muted) => {
            state.local_presence.audio_muted = muted;
            send_local_presence(ws, config, state.local_presence).await?;
        }
        MeetCommand::SetVideoMuted(muted) => {
            state.local_presence.video_muted = muted;
            send_local_presence(ws, config, state.local_presence).await?;
        }
        MeetCommand::SetRaisedHand(raised) => {
            state.local_presence.raised_hand = raised;
            send_local_presence(ws, config, state.local_presence).await?;
        }
        MeetCommand::SendJingleAccept(mut answer) => {
            if answer.responder.is_empty() {
                answer.responder.clone_from(&state.local_full_jid);
            }
            state.jingle_iq_seq = state.jingle_iq_seq.wrapping_add(1);
            let iq_id = format!("jingle_accept_{}", state.jingle_iq_seq);
            let xml = build_jingle_session_accept(&iq_id, &answer);
            info!(sid = %answer.sid, "sending Jingle session-accept");
            send_text(ws, &xml).await?;
        }
        MeetCommand::Disconnect => {}
    }
    Ok(())
}

async fn send_local_presence(
    ws: &mut WsStream,
    config: &MeetSessionConfig,
    flags: LocalPresence,
) -> Result<(), MeetRtError> {
    let stanza = build_muc_presence(
        &config.room_jid(),
        config.endpoint_id.as_str(),
        config.display_name.as_str(),
        flags,
        false,
    );
    send_text(ws, &stanza).await
}

async fn handle_stanza(
    ws: &mut WsStream,
    event_tx: &mpsc::Sender<MeetEvent>,
    state: &mut SessionState,
    raw: &str,
) -> Result<(), MeetRtError> {
    match parse_stanza(raw) {
        IncomingStanza::DiscoInfoQuery { from, id } => {
            debug!(from = %from, "replying to Jicofo disco#info query");
            send_text(ws, &build_disco_info_result(&from, &id)).await?;
        }
        IncomingStanza::Ping { from, id } => {
            send_text(ws, &build_ping_result(&from, &id)).await?;
        }
        stanza => handle_jingle_or_room_stanza(ws, event_tx, state, stanza).await?,
    }
    Ok(())
}

async fn handle_jingle_or_room_stanza(
    ws: &mut WsStream,
    event_tx: &mpsc::Sender<MeetEvent>,
    state: &mut SessionState,
    stanza: IncomingStanza,
) -> Result<(), MeetRtError> {
    let event = match stanza {
        IncomingStanza::JingleOffer(offer) => handle_jingle_offer(ws, state, offer).await?,
        IncomingStanza::JingleSourceAdd {
            from,
            iq_id,
            update,
        } => handle_jingle_source_add(ws, state, &from, &iq_id, update).await?,
        IncomingStanza::JingleSourceRemove {
            from,
            iq_id,
            update,
        } => handle_jingle_source_remove(ws, state, &from, &iq_id, update).await?,
        IncomingStanza::JingleTerminate { from, iq_id, sid } => {
            handle_jingle_terminate(ws, state, &from, &iq_id, sid).await?
        }
        other => stanza_to_event(state, other),
    };
    if let Some(ev) = event {
        let _ = emit_event(event_tx, ev).await;
    }
    Ok(())
}

async fn handle_jingle_offer(
    ws: &mut WsStream,
    state: &mut SessionState,
    offer: JingleOffer,
) -> Result<Option<MeetEvent>, MeetRtError> {
    if !state.accept_jingle_offer(&offer.from, &offer.sid) {
        warn!(
            from = %offer.from,
            sid = %offer.sid,
            "ignoring unauthenticated Jingle session-initiate"
        );
        return Ok(None);
    }
    ack_jingle_iq(ws, &offer.from, &offer.iq_id).await?;
    info!(
        sid = %offer.sid,
        contents = offer.contents.len(),
        "received Jingle session-initiate"
    );
    Ok(Some(MeetEvent::JingleOfferReceived(offer)))
}

async fn handle_jingle_source_add(
    ws: &mut WsStream,
    state: &SessionState,
    from: &str,
    iq_id: &str,
    update: JingleSourceUpdate,
) -> Result<Option<MeetEvent>, MeetRtError> {
    if !state.matches_active_jingle(from, &update.sid) {
        warn!(from, sid = %update.sid, "ignoring unauthenticated Jingle source-add");
        return Ok(None);
    }
    ack_jingle_iq(ws, from, iq_id).await?;
    Ok(Some(MeetEvent::JingleSourcesAdded(update)))
}

async fn handle_jingle_source_remove(
    ws: &mut WsStream,
    state: &SessionState,
    from: &str,
    iq_id: &str,
    update: JingleSourceUpdate,
) -> Result<Option<MeetEvent>, MeetRtError> {
    if !state.matches_active_jingle(from, &update.sid) {
        warn!(from, sid = %update.sid, "ignoring unauthenticated Jingle source-remove");
        return Ok(None);
    }
    ack_jingle_iq(ws, from, iq_id).await?;
    Ok(Some(MeetEvent::JingleSourcesRemoved(update)))
}

async fn handle_jingle_terminate(
    ws: &mut WsStream,
    state: &mut SessionState,
    from: &str,
    iq_id: &str,
    sid: String,
) -> Result<Option<MeetEvent>, MeetRtError> {
    if !state.accept_jingle_terminate(from, &sid) {
        warn!(from, %sid, "ignoring unauthenticated Jingle session-terminate");
        return Ok(None);
    }
    ack_jingle_iq(ws, from, iq_id).await?;
    Ok(Some(MeetEvent::JingleTerminated { sid }))
}

async fn ack_jingle_iq(ws: &mut WsStream, from: &str, iq_id: &str) -> Result<(), MeetRtError> {
    if !from.is_empty() && !iq_id.is_empty() {
        send_text(ws, &build_iq_result(from, iq_id)).await?;
    }
    Ok(())
}

fn stanza_to_event(state: &mut SessionState, stanza: IncomingStanza) -> Option<MeetEvent> {
    match stanza {
        IncomingStanza::ExtDiscoResult(services) => Some(MeetEvent::ExtDiscoServices(services)),
        IncomingStanza::Presence(p) => state.apply_presence(p),
        IncomingStanza::GroupChatMessage { from, body } => {
            Some(state.build_chat_event(&from, body))
        }
        IncomingStanza::Error(msg) => Some(MeetEvent::Error(msg)),
        _ => None,
    }
}

pub(super) async fn send_text(ws: &mut WsStream, xml: &str) -> Result<(), MeetRtError> {
    ws.send(Message::Text(xml.to_owned().into()))
        .await
        .map_err(|err| MeetRtError::WebSocket(err.to_string()))
}

fn ensure_rustls_provider() {
    #[expect(
        deprecated,
        clippy::let_underscore_must_use,
        reason = "ring provider avoids aws-lc-rs C/NASM build requirements on Windows MSVC; install_default returns Err if already installed"
    )]
    let _ = rustls::crypto::ring::default_provider().install_default();
}

#[cfg(test)]
mod tests {
    use super::ensure_rustls_provider;

    #[test]
    fn installs_default_rustls_crypto_provider_idempotently() {
        ensure_rustls_provider();
        ensure_rustls_provider();
        assert!(rustls::crypto::CryptoProvider::get_default().is_some());
    }
}
