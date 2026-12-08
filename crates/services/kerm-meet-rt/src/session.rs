//! Async XMPP-over-WebSocket signaling session managing handshake, presence, chat, and Jingle.

mod handshake;
mod state;

use std::{fmt, time::Duration};

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::{
    connect_async,
    tungstenite::{ClientRequestBuilder, Message},
};
use tracing::{debug, info, warn};

use self::state::SessionState;
use crate::{
    DisplayName, EndpointId, MeetCommand, MeetEvent, MeetRtError, RoomName,
    event::ConnectionState,
    validation::{
        DEFAULT_FOCUS_JID, DEFAULT_MUC_DOMAIN, DEFAULT_WS_BASE, DEFAULT_XMPP_DOMAIN,
        build_xmpp_ws_url,
    },
    xml::{
        IncomingStanza, LocalPresence, build_disco_info_result, build_groupchat_message,
        build_muc_leave, build_muc_presence, build_ping_result, build_stream_close, parse_stanza,
    },
};

const DEFAULT_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);

/// Configuration for [`run_session`].
///
/// Redacts `jwt` in [`fmt::Debug`].
#[derive(Clone)]
pub struct MeetSessionConfig {
    /// WebSocket endpoint base URL (defaults to production `wss://kmeet.infomaniak.com/xmpp-websocket`).
    pub ws_base: String,
    /// XMPP domain (`kmeet.infomaniak.com`).
    pub xmpp_domain: String,
    /// MUC host (`muc.kmeet.infomaniak.com`).
    pub muc_domain: String,
    /// Jicofo focus JID (`focus.kmeet.infomaniak.com`).
    pub focus_jid: String,
    /// Target room slug.
    pub room: RoomName,
    /// Local participant display name.
    pub display_name: DisplayName,
    /// Local MUC endpoint resource ID.
    pub endpoint_id: EndpointId,
    /// Optional JWT for authenticated rooms (redacted in logs).
    pub jwt: Option<String>,
    /// Handshake timeout per step.
    pub handshake_timeout: Duration,
}

impl fmt::Debug for MeetSessionConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MeetSessionConfig")
            .field("ws_base", &self.ws_base)
            .field("xmpp_domain", &self.xmpp_domain)
            .field("muc_domain", &self.muc_domain)
            .field("focus_jid", &self.focus_jid)
            .field("room", &self.room)
            .field("display_name", &self.display_name)
            .field("endpoint_id", &self.endpoint_id)
            .field("jwt", &self.jwt.as_ref().map(|_| "[REDACTED]"))
            .field("handshake_timeout", &self.handshake_timeout)
            .finish()
    }
}

impl MeetSessionConfig {
    /// Builds a production configuration for joining `room` as `display_name`.
    #[must_use]
    pub fn production(room: RoomName, display_name: DisplayName) -> Self {
        Self {
            ws_base: DEFAULT_WS_BASE.to_owned(),
            xmpp_domain: DEFAULT_XMPP_DOMAIN.to_owned(),
            muc_domain: DEFAULT_MUC_DOMAIN.to_owned(),
            focus_jid: DEFAULT_FOCUS_JID.to_owned(),
            room,
            display_name,
            endpoint_id: EndpointId::generate(),
            jwt: None,
            handshake_timeout: DEFAULT_HANDSHAKE_TIMEOUT,
        }
    }

    /// Returns `<room>@<muc_domain>`.
    #[must_use]
    pub fn room_jid(&self) -> String {
        format!("{}@{}", self.room.as_str(), self.muc_domain)
    }
}

type WsStream =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Connects to a room via RFC 7395 XMPP-over-WebSocket and pumps events until disconnected.
pub async fn run_session(
    config: MeetSessionConfig,
    event_tx: mpsc::Sender<MeetEvent>,
    mut cmd_rx: mpsc::Receiver<MeetCommand>,
) {
    let _ = event_tx
        .send(MeetEvent::ConnectionChanged(ConnectionState::Connecting))
        .await;

    match connect_and_run(&config, &event_tx, &mut cmd_rx).await {
        Ok(()) => info!(
            room = config.room.as_str(),
            "kerm-meet-rt session ended cleanly"
        ),
        Err(err) => {
            warn!(room = config.room.as_str(), error = %err, "kerm-meet-rt session failed");
            let _ = event_tx.send(MeetEvent::Error(err.to_string())).await;
        }
    }

    let _ = event_tx
        .send(MeetEvent::ConnectionChanged(ConnectionState::Disconnected))
        .await;
}

async fn connect_and_run(
    config: &MeetSessionConfig,
    event_tx: &mpsc::Sender<MeetEvent>,
    cmd_rx: &mut mpsc::Receiver<MeetCommand>,
) -> Result<(), MeetRtError> {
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

    let _ = event_tx
        .send(MeetEvent::ConnectionChanged(ConnectionState::Connected))
        .await;
    let _ = event_tx
        .send(MeetEvent::JoinedRoom {
            room: config.room.as_str().to_owned(),
            local_endpoint_id: config.endpoint_id.as_str().to_owned(),
        })
        .await;

    pump_loop(&mut ws, config, event_tx, cmd_rx, &mut state).await
}

async fn pump_loop(
    ws: &mut WsStream,
    config: &MeetSessionConfig,
    event_tx: &mpsc::Sender<MeetEvent>,
    cmd_rx: &mut mpsc::Receiver<MeetCommand>,
    state: &mut SessionState,
) -> Result<(), MeetRtError> {
    loop {
        tokio::select! {
            maybe_cmd = cmd_rx.recv() => {
                match maybe_cmd {
                    Some(MeetCommand::Disconnect) | None => {
                        let _ = send_text(ws, &build_muc_leave(&config.room_jid(), config.endpoint_id.as_str())).await;
                        let _ = send_text(ws, build_stream_close()).await;
                        let _ = ws.close(None).await;
                        return Ok(());
                    }
                    Some(cmd) => handle_command(ws, config, state, cmd).await?,
                }
            }
            maybe_msg = ws.next() => {
                match maybe_msg {
                    Some(Ok(Message::Text(text))) => {
                        handle_stanza(ws, event_tx, state, &text).await?;
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        let _ = ws.send(Message::Pong(payload)).await;
                    }
                    Some(Ok(Message::Close(_))) | None => return Ok(()),
                    Some(Err(err)) => return Err(MeetRtError::WebSocket(err.to_string())),
                    Some(Ok(_)) => {}
                }
            }
        }
    }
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
        other => {
            if let Some(ev) = stanza_to_event(state, other) {
                let _ = event_tx.send(ev).await;
            }
        }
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
        IncomingStanza::JingleOffer(offer) => {
            info!(sid = %offer.sid, contents = offer.contents.len(), "received Jingle session-initiate");
            Some(MeetEvent::JingleOfferReceived(offer))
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

fn sanitize_connect_error(raw: &str, jwt: Option<&str>) -> String {
    let mut sanitized = redact_query_token(raw);
    if let Some(secret) = jwt.map(str::trim).filter(|s| !s.is_empty()) {
        sanitized = sanitized.replace(secret, "[REDACTED]");
    }
    sanitized
}

fn redact_query_token(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(idx) = rest.find("token=") {
        let value_start = idx + "token=".len();
        out.push_str(&rest[..value_start]);
        out.push_str("[REDACTED]");
        let after = &rest[value_start..];
        let value_end = after
            .find(['&', ' ', '\t', '\r', '\n', '\'', '"', ')', '>'])
            .unwrap_or(after.len());
        rest = &after[value_end..];
    }
    out.push_str(rest);
    out
}
