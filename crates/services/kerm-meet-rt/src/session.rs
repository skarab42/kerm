//! Async XMPP-over-WebSocket signaling session managing handshake, presence, chat, and Jingle.

mod config;
mod handshake;
mod stanza;
mod state;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::{
    connect_async,
    tungstenite::{ClientRequestBuilder, Message},
};
use tracing::{debug, info, warn};

pub use self::config::MeetSessionConfig;
use self::{config::sanitize_connect_error, stanza::handle_stanza, state::SessionState};
use crate::{
    MediaFlags, MeetCommand, MeetEvent, MeetRtError,
    event::ConnectionState,
    validation::build_xmpp_ws_url,
    xml::{
        IncomingStanza, build_groupchat_message, build_jingle_session_accept, build_muc_leave,
        build_muc_presence, build_ping_iq, build_stream_close, parse_stanza,
    },
};

type WsStream =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

const BIND_IQ_ID: &str = "bind_1";
const EXTDISCO_IQ_ID: &str = "ext_1";
const CONF_IQ_ID: &str = "conf_1";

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
            let event = match err {
                MeetRtError::RoomJoin(failure) => MeetEvent::RoomJoinFailed(failure),
                other => MeetEvent::Error(other.to_string()),
            };
            let _ = emit_event(&event_tx, event).await;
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
    kerm_core::ensure_rustls_provider();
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
    let Some(pending_commands) =
        handshake::perform_handshake(&mut ws, config, event_tx, cmd_rx, &mut state).await?
    else {
        return Ok(());
    };

    if !emit_room_joined(event_tx, config).await {
        return Ok(());
    }

    if state.local_presence != MediaFlags::default() {
        send_local_presence(&mut ws, config, state.local_presence).await?;
    }
    for command in pending_commands {
        handle_command(&mut ws, config, &mut state, command).await?;
    }
    pump_loop(&mut ws, config, event_tx, cmd_rx, &mut state).await
}

async fn emit_room_joined(event_tx: &mpsc::Sender<MeetEvent>, config: &MeetSessionConfig) -> bool {
    emit_event(
        event_tx,
        MeetEvent::ConnectionChanged(ConnectionState::Connected),
    )
    .await
        && emit_event(
            event_tx,
            MeetEvent::JoinedRoom {
                room: config.room.as_str().to_owned(),
                local_endpoint_id: config.endpoint_id.as_str().to_owned(),
            },
        )
        .await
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
                if let Some(missed_id) = state.pending_ping_id.take() {
                    warn!(ping_id = %missed_id, "XMPP keepalive pong timed out");
                    return Err(MeetRtError::Protocol(format!(
                        "XMPP keepalive pong timed out (id={missed_id})"
                    )));
                }
                ping_seq = ping_seq.wrapping_add(1);
                let ping_id = format!("ping_{ping_seq}");
                let iq = build_ping_iq(&ping_id, &config.xmpp_domain);
                send_text(ws, &iq).await?;
                state.pending_ping_id = Some(ping_id);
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
    let leave = build_muc_leave(&config.occupant_jid());
    if let Err(err) = send_text(ws, &leave).await {
        debug!(error = %err, "failed to send MUC leave during disconnect");
    }
    close_xmpp_transport(ws).await;
}

async fn close_xmpp_transport(ws: &mut WsStream) {
    if let Err(err) = send_text(ws, &build_stream_close()).await {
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
        Some(Ok(Message::Text(text))) => {
            let stanza = parse_stanza(&text);
            if matches!(stanza, IncomingStanza::StreamClose) {
                close_xmpp_transport(ws).await;
                return Ok(false);
            }
            handle_stanza(ws, event_tx, state, stanza).await?;
        }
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
        MeetCommand::SetAudioMuted(_)
        | MeetCommand::SetVideoMuted(_)
        | MeetCommand::SetRaisedHand(_) => {
            state.apply_media_command(&cmd);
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
    flags: MediaFlags,
) -> Result<(), MeetRtError> {
    let stanza = build_muc_presence(
        &config.occupant_jid(),
        config.display_name.as_str(),
        flags,
        false,
    );
    send_text(ws, &stanza).await
}

pub(super) async fn send_text(ws: &mut WsStream, xml: &str) -> Result<(), MeetRtError> {
    ws.send(Message::Text(xml.to_owned().into()))
        .await
        .map_err(|err| MeetRtError::WebSocket(err.to_string()))
}
