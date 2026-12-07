//! Async XMPP-over-WebSocket signaling session managing handshake, presence, chat, and Jingle.

mod handshake;

use std::{collections::HashMap, time::Duration};

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::{
    connect_async,
    tungstenite::{ClientRequestBuilder, Message},
};
use tracing::{debug, info, warn};

use crate::{
    DisplayName, EndpointId, MeetCommand, MeetEvent, MeetRtError, Participant, RoomMessage,
    RoomName,
    event::ConnectionState,
    validation::{
        DEFAULT_FOCUS_JID, DEFAULT_MUC_DOMAIN, DEFAULT_WS_BASE, DEFAULT_XMPP_DOMAIN,
        build_xmpp_ws_url,
    },
    xml::{
        IncomingStanza, LocalPresence, PresenceStanza, build_disco_info_result,
        build_groupchat_message, build_muc_leave, build_muc_presence, build_ping_result,
        build_stream_close, parse_stanza,
    },
};

const DEFAULT_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);

/// Configuration for [`run_session`].
#[derive(Debug, Clone)]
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
///
/// Emits [`MeetEvent`]s on `event_tx` and consumes [`MeetCommand`]s from `cmd_rx`.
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
        .map_err(|err| MeetRtError::Protocol(format!("invalid WS URI: {err}")))?;
    let request = ClientRequestBuilder::new(uri).with_sub_protocol("xmpp");

    let (mut ws, _) = connect_async(request)
        .await
        .map_err(|err| MeetRtError::WebSocket(err.to_string()))?;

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

pub(super) async fn handle_stanza(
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

pub(super) struct SessionState {
    local_endpoint_id: String,
    local_presence: LocalPresence,
    participants: HashMap<String, Participant>,
}

impl SessionState {
    pub(super) fn new(config: &MeetSessionConfig) -> Self {
        Self {
            local_endpoint_id: config.endpoint_id.as_str().to_owned(),
            local_presence: LocalPresence::default(),
            participants: HashMap::new(),
        }
    }

    fn apply_presence(&mut self, stanza: PresenceStanza) -> Option<MeetEvent> {
        let (_, resource) = stanza.from.rsplit_once('/')?;
        if resource.is_empty() || resource == "focus" {
            return None;
        }
        if stanza.presence_type.as_deref() == Some("unavailable") {
            self.participants.remove(resource);
            return Some(MeetEvent::ParticipantLeft {
                endpoint_id: resource.to_owned(),
            });
        }

        let is_self = resource == self.local_endpoint_id;
        let entry = self
            .participants
            .entry(resource.to_owned())
            .or_insert_with(|| Participant {
                endpoint_id: resource.to_owned(),
                nick: resource.to_owned(),
                media: crate::MediaFlags::default(),
                role: None,
                is_self,
            });
        if let Some(nick) = stanza.nick {
            entry.nick = nick;
        }
        if let Some(audio) = stanza.audio_muted {
            entry.media.audio_muted = audio;
        }
        if let Some(video) = stanza.video_muted {
            entry.media.video_muted = video;
        }
        if let Some(hand) = stanza.raised_hand {
            entry.media.raised_hand = hand;
        }
        if let Some(role) = stanza.role {
            entry.role = Some(role);
        }
        Some(MeetEvent::ParticipantUpserted(entry.clone()))
    }

    fn build_chat_event(&self, from: &str, body: String) -> MeetEvent {
        let sender_id = from.rsplit_once('/').map_or(from, |(_, r)| r).to_owned();
        let sender_nick = self
            .participants
            .get(&sender_id)
            .map_or_else(|| sender_id.clone(), |p| p.nick.clone());
        let timestamp_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|d| i64::try_from(d.as_millis()).ok())
            .unwrap_or(0);
        MeetEvent::MessageReceived(RoomMessage {
            is_self: sender_id == self.local_endpoint_id,
            sender_id,
            sender_nick,
            body,
            timestamp_ms,
        })
    }
}
