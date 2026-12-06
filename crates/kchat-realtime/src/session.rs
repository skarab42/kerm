//! Async Pusher v7 session manager with handshake, channel auth, heartbeat, and reconnect.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use kchat_api::{KchatClient, Subdomain};
use tokio::{
    net::TcpStream,
    sync::mpsc,
    time::{Instant, sleep, sleep_until},
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};
use tracing::{debug, warn};
use url::Url;
use uuid::Uuid;

use crate::{
    RealtimeError,
    backoff::ReconnectBackoff,
    event::{ConnectionState, RealtimeEvent, classify_event_scope, normalize_event_name},
    protocol::{
        ConnectionEstablished, DEFAULT_ACTIVITY_TIMEOUT_SECS, IncomingFrame, TypingPayload,
        WorkspaceSubscription, build_pusher_url, encode_client_typing, encode_ping, encode_pong,
        encode_subscribe, encode_unsubscribe, presence_channel_name,
    },
};

/// Default maximum time to wait for a `pusher:pong` reply after sending `pusher:ping`.
pub const DEFAULT_PONG_TIMEOUT: Duration = Duration::from_secs(30);

/// Default maximum time to wait for WebSocket connect and `pusher:connection_established`.
pub const DEFAULT_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);

type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Configuration for [`run_session`].
#[derive(Debug, Clone)]
pub struct PusherConfig {
    /// Workspaces whose private/presence channels should be authorized and subscribed.
    pub subscriptions: Vec<WorkspaceSubscription>,
    /// Optional WebSocket URL override (intended for local tests).
    pub ws_url_override: Option<Url>,
    /// Maximum time to wait for `pusher:pong` after sending `pusher:ping`.
    pub pong_timeout: Duration,
    /// Maximum time to wait for WebSocket connect and initial Pusher handshake.
    pub handshake_timeout: Duration,
}

impl PusherConfig {
    /// Creates a production configuration for the given workspace subscriptions.
    #[must_use]
    pub const fn new(subscriptions: Vec<WorkspaceSubscription>) -> Self {
        Self {
            subscriptions,
            ws_url_override: None,
            pong_timeout: DEFAULT_PONG_TIMEOUT,
            handshake_timeout: DEFAULT_HANDSHAKE_TIMEOUT,
        }
    }
}

/// Dynamic commands sent from the caller into an active [`run_session`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RealtimeCommand {
    /// Subscribe to `presence-channel.<channel_id>` (unsubscribing any previous channel).
    WatchChannel {
        /// Workspace subdomain for `POST /broadcasting/auth`.
        subdomain: Subdomain,
        /// Active channel UUID to watch for typing/presence events.
        channel_id: Uuid,
    },
    /// Broadcast a `client-user_typing` event on `presence-channel.<channel_id>`.
    SendTyping {
        /// Channel UUID where the local user is typing.
        channel_id: Uuid,
        /// Local user's team-scoped UUID.
        user_id: Uuid,
    },
}

struct SessionState<'a> {
    api: &'a KchatClient,
    config: &'a PusherConfig,
    tx: &'a mpsc::Sender<RealtimeEvent>,
    watched_channel: Option<(Subdomain, Uuid)>,
}

/// Runs the Pusher v7 real-time loop until `tx` is closed by the consumer.
///
/// Automatically reconnects with exponential backoff on network errors or heartbeat timeouts.
pub async fn run_session(
    api: &KchatClient,
    config: &PusherConfig,
    tx: &mpsc::Sender<RealtimeEvent>,
    cmd_rx: &mut mpsc::Receiver<RealtimeCommand>,
) {
    let mut backoff = ReconnectBackoff::default();
    let mut session = SessionState {
        api,
        config,
        tx,
        watched_channel: None,
    };

    while !tx.is_closed() {
        let _ = tx
            .send(RealtimeEvent::Connection(ConnectionState::Connecting))
            .await;

        if let Err(err) = run_single_connection(&mut session, cmd_rx, &mut backoff).await {
            warn!(error = %err, "kChat Pusher session interrupted");
            let _ = tx.send(RealtimeEvent::Warning(err.to_string())).await;
        }

        if !wait_reconnect_delay(&mut backoff, tx).await {
            break;
        }
    }

    let _ = tx
        .send(RealtimeEvent::Connection(ConnectionState::Disconnected))
        .await;
}

async fn wait_reconnect_delay(
    backoff: &mut ReconnectBackoff,
    tx: &mpsc::Sender<RealtimeEvent>,
) -> bool {
    if tx.is_closed() {
        return false;
    }

    let (attempt, delay) = backoff.next_delay();
    let _ = tx
        .send(RealtimeEvent::Connection(ConnectionState::Reconnecting {
            attempt,
            delay_secs: delay.as_secs(),
        }))
        .await;

    tokio::select! {
        () = sleep(delay) => true,
        () = tx.closed() => false,
    }
}

async fn run_single_connection(
    session: &mut SessionState<'_>,
    cmd_rx: &mut mpsc::Receiver<RealtimeCommand>,
    backoff: &mut ReconnectBackoff,
) -> Result<(), RealtimeError> {
    let url = build_pusher_url(session.config.ws_url_override.as_ref())?;
    let Some(mut ws) = connect_bounded(&url, session.config.handshake_timeout, session.tx).await?
    else {
        return Ok(());
    };

    let Some(established) =
        await_handshake_bounded(&mut ws, session.config.handshake_timeout, session.tx).await?
    else {
        return Ok(());
    };
    let activity_secs = established
        .activity_timeout
        .unwrap_or(DEFAULT_ACTIVITY_TIMEOUT_SECS)
        .max(10);

    backoff.reset();
    let _ = session
        .tx
        .send(RealtimeEvent::Connection(ConnectionState::Connected))
        .await;
    subscribe_all(&mut ws, session, &established.socket_id).await?;

    if let Some((subdomain, channel_id)) = session.watched_channel.clone() {
        let ch = presence_channel_name(channel_id);
        subscribe_one(&mut ws, session, &subdomain, &established.socket_id, &ch).await?;
    }

    pump_frames(
        &mut ws,
        session,
        cmd_rx,
        &established.socket_id,
        Duration::from_secs(activity_secs),
    )
    .await
}

async fn connect_bounded(
    url: &Url,
    timeout: Duration,
    tx: &mpsc::Sender<RealtimeEvent>,
) -> Result<Option<WsStream>, RealtimeError> {
    tokio::select! {
        biased;
        () = tx.closed() => Ok(None),
        () = sleep(timeout) => Err(RealtimeError::Protocol("WebSocket connect timeout".to_owned())),
        res = connect_async(url.as_str()) => Ok(Some(res?.0)),
    }
}

async fn await_handshake_bounded(
    ws: &mut WsStream,
    timeout: Duration,
    tx: &mpsc::Sender<RealtimeEvent>,
) -> Result<Option<ConnectionEstablished>, RealtimeError> {
    tokio::select! {
        biased;
        () = tx.closed() => Ok(None),
        () = sleep(timeout) => Err(RealtimeError::Protocol("Pusher handshake timeout".to_owned())),
        res = await_handshake(ws) => Ok(Some(res?)),
    }
}

async fn await_handshake(ws: &mut WsStream) -> Result<ConnectionEstablished, RealtimeError> {
    while let Some(item) = ws.next().await {
        let msg = item?;
        if let Message::Text(text) = msg {
            let frame: IncomingFrame = serde_json::from_str(text.as_str())?;
            if frame.event == "pusher:connection_established" {
                return frame.decode_data();
            }
            return Err(RealtimeError::Protocol(format!(
                "expected pusher:connection_established, got {}",
                frame.event
            )));
        }
    }

    Err(RealtimeError::Protocol(
        "WebSocket closed before pusher:connection_established".to_owned(),
    ))
}

async fn subscribe_all(
    ws: &mut WsStream,
    session: &SessionState<'_>,
    socket_id: &str,
) -> Result<(), RealtimeError> {
    for sub in &session.config.subscriptions {
        for channel in sub.channel_names() {
            subscribe_one(ws, session, &sub.subdomain, socket_id, &channel).await?;
        }
    }
    Ok(())
}

async fn subscribe_one(
    ws: &mut WsStream,
    session: &SessionState<'_>,
    subdomain: &Subdomain,
    socket_id: &str,
    channel: &str,
) -> Result<(), RealtimeError> {
    let auth_result = tokio::select! {
        biased;
        () = session.tx.closed() => return Ok(()),
        res = session.api.authorize_broadcasting_channel(subdomain, socket_id, channel) => res,
    };
    match auth_result {
        Ok(auth) => {
            let payload = encode_subscribe(channel, &auth)?;
            ws.send(Message::Text(payload.into())).await?;
        }
        Err(err) => {
            warn!(%channel, error = %err, "broadcasting auth failed");
            let _ = session
                .tx
                .send(RealtimeEvent::Warning(format!(
                    "failed to authorize {channel}: {err}"
                )))
                .await;
        }
    }
    Ok(())
}

struct HeartbeatState {
    awaiting_pong: bool,
    cmd_open: bool,
    deadline: Instant,
    activity_timeout: Duration,
    pong_timeout: Duration,
}

async fn pump_frames(
    ws: &mut WsStream,
    session: &mut SessionState<'_>,
    cmd_rx: &mut mpsc::Receiver<RealtimeCommand>,
    socket_id: &str,
    activity_timeout: Duration,
) -> Result<(), RealtimeError> {
    let mut hb = HeartbeatState {
        awaiting_pong: false,
        cmd_open: true,
        deadline: Instant::now() + activity_timeout,
        activity_timeout,
        pong_timeout: session.config.pong_timeout,
    };

    while !pump_step(ws, session, cmd_rx, socket_id, &mut hb).await? {}
    Ok(())
}

enum PumpSignal {
    Closed,
    Command(Option<RealtimeCommand>),
    Heartbeat,
    Message(Option<Result<Message, tokio_tungstenite::tungstenite::Error>>),
}

async fn next_pump_signal(
    ws: &mut WsStream,
    tx: &mpsc::Sender<RealtimeEvent>,
    cmd_rx: &mut mpsc::Receiver<RealtimeCommand>,
    cmd_open: bool,
    deadline: Instant,
) -> PumpSignal {
    tokio::select! {
        biased;
        () = tx.closed() => PumpSignal::Closed,
        cmd = cmd_rx.recv(), if cmd_open => PumpSignal::Command(cmd),
        () = sleep_until(deadline) => PumpSignal::Heartbeat,
        msg = ws.next() => PumpSignal::Message(msg),
    }
}

async fn pump_step(
    ws: &mut WsStream,
    session: &mut SessionState<'_>,
    cmd_rx: &mut mpsc::Receiver<RealtimeCommand>,
    socket_id: &str,
    hb: &mut HeartbeatState,
) -> Result<bool, RealtimeError> {
    match next_pump_signal(ws, session.tx, cmd_rx, hb.cmd_open, hb.deadline).await {
        PumpSignal::Closed => {
            let _ = ws.close(None).await;
            Ok(true)
        }
        PumpSignal::Command(Some(cmd)) => {
            handle_command(ws, session, socket_id, cmd).await?;
            Ok(false)
        }
        PumpSignal::Command(None) => {
            hb.cmd_open = false;
            Ok(false)
        }
        PumpSignal::Heartbeat => {
            hb.deadline =
                handle_heartbeat_timeout(ws, &mut hb.awaiting_pong, hb.pong_timeout).await?;
            Ok(false)
        }
        PumpSignal::Message(msg) => handle_incoming_item(ws, msg, hb, session.tx).await,
    }
}

async fn handle_incoming_item(
    ws: &mut WsStream,
    maybe_msg: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>,
    hb: &mut HeartbeatState,
    tx: &mpsc::Sender<RealtimeEvent>,
) -> Result<bool, RealtimeError> {
    let Some(item) = maybe_msg else {
        return Err(RealtimeError::Protocol("WebSocket stream ended".to_owned()));
    };
    let closed = handle_ws_message(ws, item?, &mut hb.awaiting_pong, tx).await?;
    if !hb.awaiting_pong {
        hb.deadline = Instant::now() + hb.activity_timeout;
    }
    Ok(closed)
}

async fn handle_heartbeat_timeout(
    ws: &mut WsStream,
    awaiting_pong: &mut bool,
    pong_timeout: Duration,
) -> Result<Instant, RealtimeError> {
    if *awaiting_pong {
        return Err(RealtimeError::Protocol("pusher:pong timeout".to_owned()));
    }
    ws.send(Message::Text(encode_ping().into())).await?;
    *awaiting_pong = true;
    Ok(Instant::now() + pong_timeout)
}

async fn handle_command(
    ws: &mut WsStream,
    session: &mut SessionState<'_>,
    socket_id: &str,
    cmd: RealtimeCommand,
) -> Result<(), RealtimeError> {
    match cmd {
        RealtimeCommand::WatchChannel {
            subdomain,
            channel_id,
        } => {
            if let Some((_, prev_id)) = session.watched_channel {
                if prev_id == channel_id {
                    return Ok(());
                }
                let unsub = encode_unsubscribe(&presence_channel_name(prev_id))?;
                ws.send(Message::Text(unsub.into())).await?;
            }
            let ch = presence_channel_name(channel_id);
            subscribe_one(ws, session, &subdomain, socket_id, &ch).await?;
            session.watched_channel = Some((subdomain, channel_id));
        }
        RealtimeCommand::SendTyping {
            channel_id,
            user_id,
        } => {
            if session
                .watched_channel
                .as_ref()
                .is_some_and(|(_, id)| *id == channel_id)
            {
                let payload = encode_client_typing(channel_id, user_id)?;
                ws.send(Message::Text(payload.into())).await?;
            }
        }
    }
    Ok(())
}

async fn handle_ws_message(
    ws: &mut WsStream,
    msg: Message,
    awaiting_pong: &mut bool,
    tx: &mpsc::Sender<RealtimeEvent>,
) -> Result<bool, RealtimeError> {
    match msg {
        Message::Text(text) => handle_text_frame(ws, text.as_str(), awaiting_pong, tx).await?,
        Message::Ping(payload) => ws.send(Message::Pong(payload)).await?,
        Message::Close(_) => return Ok(true),
        Message::Binary(_) | Message::Pong(_) | Message::Frame(_) => {}
    }
    Ok(false)
}

async fn handle_text_frame(
    ws: &mut WsStream,
    text: &str,
    awaiting_pong: &mut bool,
    tx: &mpsc::Sender<RealtimeEvent>,
) -> Result<(), RealtimeError> {
    let frame: IncomingFrame = serde_json::from_str(text)?;
    match frame.event.as_str() {
        "pusher:pong" => *awaiting_pong = false,
        "pusher:ping" => ws.send(Message::Text(encode_pong().into())).await?,
        "pusher_internal:subscription_succeeded" => {
            if let Some(channel) = frame.channel {
                let _ = tx.send(RealtimeEvent::Subscribed { channel }).await;
            }
        }
        "pusher:error" => {
            let _ = tx
                .send(RealtimeEvent::Warning(format!(
                    "Pusher server error: {:?}",
                    frame.data
                )))
                .await;
        }
        "client-user_typing" => {
            if let Ok(typing) = TypingPayload::from_frame(&frame) {
                let _ = tx
                    .send(RealtimeEvent::Typing {
                        channel_id: typing.channel_id,
                        user_id: typing.user_id,
                    })
                    .await;
            }
        }
        _ => dispatch_domain_event(&frame, tx).await,
    }
    Ok(())
}

async fn dispatch_domain_event(frame: &IncomingFrame, tx: &mpsc::Sender<RealtimeEvent>) {
    if let Some(scope) = classify_event_scope(&frame.event) {
        let event = RealtimeEvent::Domain {
            scope,
            event_name: normalize_event_name(&frame.event),
            channel: frame.channel.clone(),
            data: frame.parsed_data_value(),
        };
        let _ = tx.send(event).await;
    } else {
        debug!(event = %frame.event, "ignoring unclassified Pusher event");
    }
}
