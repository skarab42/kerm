//! Async Pusher v7 session manager with handshake, channel auth, heartbeat, and reconnect.

mod pump;

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use kerm_chat_api::{ApiError, ChatClient, Subdomain};
use tokio::{net::TcpStream, sync::mpsc, time::sleep};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};
use tracing::warn;
use url::Url;
use uuid::Uuid;

use self::pump::pump_frames;
use crate::{
    RealtimeError,
    backoff::ReconnectBackoff,
    event::{ConnectionState, RealtimeEvent},
    protocol::{
        ConnectionEstablished, DEFAULT_ACTIVITY_TIMEOUT_SECS, IncomingFrame, WorkspaceSubscription,
        build_pusher_url, encode_subscribe, presence_channel_name,
    },
};

/// Default maximum time to wait for a `pusher:pong` reply after sending `pusher:ping`.
pub const DEFAULT_PONG_TIMEOUT: Duration = Duration::from_secs(30);

/// Default maximum time to wait for WebSocket connect and `pusher:connection_established`.
pub const DEFAULT_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);

/// Minimum healthy session uptime required before resetting reconnect backoff.
pub const DEFAULT_MIN_STABLE_UPTIME: Duration = Duration::from_secs(5);

/// Upper bound on server-supplied Pusher `activity_timeout` (1 hour) to prevent clock overflow.
pub const MAX_ACTIVITY_TIMEOUT_SECS: u64 = 3_600;

pub(super) type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Configuration for [`run_session`].
#[derive(Debug, Clone)]
pub struct PusherConfig {
    /// Workspaces whose private/presence channels should be authorized and subscribed.
    pub subscriptions: Vec<WorkspaceSubscription>,
    /// Optional WebSocket URL override (intended for local tests).
    pub ws_url_override: Option<Url>,
    /// Optional activity timeout override before sending `pusher:ping` (intended for local tests).
    pub activity_timeout_override: Option<Duration>,
    /// Maximum time to wait for `pusher:pong` after sending `pusher:ping`.
    pub pong_timeout: Duration,
    /// Maximum time to wait for WebSocket connect and initial Pusher handshake.
    pub handshake_timeout: Duration,
    /// Minimum duration a connection must stay up after subscribing before resetting backoff.
    pub min_stable_uptime: Duration,
}

impl PusherConfig {
    /// Creates a production configuration for the given workspace subscriptions.
    #[must_use]
    pub const fn new(subscriptions: Vec<WorkspaceSubscription>) -> Self {
        Self {
            subscriptions,
            ws_url_override: None,
            activity_timeout_override: None,
            pong_timeout: DEFAULT_PONG_TIMEOUT,
            handshake_timeout: DEFAULT_HANDSHAKE_TIMEOUT,
            min_stable_uptime: DEFAULT_MIN_STABLE_UPTIME,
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

pub(super) struct SessionState<'a> {
    pub(super) api: &'a ChatClient,
    pub(super) config: &'a PusherConfig,
    pub(super) tx: &'a mpsc::Sender<RealtimeEvent>,
    pub(super) watched_channel: Option<(Subdomain, Uuid)>,
}

/// Runs the Pusher v7 real-time loop until `tx` is closed by the consumer.
///
/// Automatically reconnects with exponential backoff on network errors or heartbeat timeouts.
pub async fn run_session(
    api: &ChatClient,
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

    while send_event(tx, RealtimeEvent::Connection(ConnectionState::Connecting)).await {
        if let Err(err) = run_single_connection(&mut session, cmd_rx, &mut backoff).await
            && !report_session_error(tx, &err).await
        {
            break;
        }
        if !wait_reconnect_delay(&mut backoff, tx).await {
            break;
        }
    }

    let _ = send_event(tx, RealtimeEvent::Connection(ConnectionState::Disconnected)).await;
}

async fn report_session_error(tx: &mpsc::Sender<RealtimeEvent>, err: &RealtimeError) -> bool {
    warn!(error = %err, "kChat Pusher session interrupted");
    send_event(tx, RealtimeEvent::Warning(err.to_string())).await
}

async fn send_event(tx: &mpsc::Sender<RealtimeEvent>, event: RealtimeEvent) -> bool {
    if tx.send(event).await.is_err() {
        tracing::debug!("kChat realtime consumer channel closed");
        return false;
    }
    true
}

async fn wait_reconnect_delay(
    backoff: &mut ReconnectBackoff,
    tx: &mpsc::Sender<RealtimeEvent>,
) -> bool {
    if tx.is_closed() {
        return false;
    }

    let (attempt, delay) = backoff.next_delay();
    if !send_event(
        tx,
        RealtimeEvent::Connection(ConnectionState::Reconnecting {
            attempt,
            delay_secs: delay.as_secs(),
        }),
    )
    .await
    {
        return false;
    }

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
    let activity_timeout = session.config.activity_timeout_override.unwrap_or_else(|| {
        Duration::from_secs(
            established
                .activity_timeout
                .unwrap_or(DEFAULT_ACTIVITY_TIMEOUT_SECS)
                .clamp(10, MAX_ACTIVITY_TIMEOUT_SECS),
        )
    });

    if !subscribe_all(&mut ws, session, &established.socket_id).await? {
        return Ok(());
    }
    if !resubscribe_watched_channel(&mut ws, session, cmd_rx, &established.socket_id).await? {
        return Ok(());
    }

    if !send_event(
        session.tx,
        RealtimeEvent::Connection(ConnectionState::Connected),
    )
    .await
    {
        return Ok(());
    }
    let connected_at = tokio::time::Instant::now();

    let result = pump_frames(
        &mut ws,
        session,
        cmd_rx,
        &established.socket_id,
        activity_timeout,
    )
    .await;

    if connected_at.elapsed() >= session.config.min_stable_uptime {
        backoff.reset();
    }
    result
}

/// Applies any `WatchChannel` commands queued while disconnected so reconnect subscribes
/// directly to the latest target channel without churning the previous one.
fn drain_queued_watch_commands(
    session: &mut SessionState<'_>,
    cmd_rx: &mut mpsc::Receiver<RealtimeCommand>,
) {
    while let Ok(cmd) = cmd_rx.try_recv() {
        if let RealtimeCommand::WatchChannel {
            subdomain,
            channel_id,
        } = cmd
        {
            session.watched_channel = Some((subdomain, channel_id));
        }
    }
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

async fn resubscribe_watched_channel(
    ws: &mut WsStream,
    session: &mut SessionState<'_>,
    cmd_rx: &mut mpsc::Receiver<RealtimeCommand>,
    socket_id: &str,
) -> Result<bool, RealtimeError> {
    if session.watched_channel.is_some() {
        drain_queued_watch_commands(session, cmd_rx);
    }
    if let Some((subdomain, channel_id)) = session.watched_channel.clone() {
        let ch = presence_channel_name(channel_id);
        match subscribe_one(ws, session, &subdomain, socket_id, &ch).await? {
            SubscribeOutcome::Subscribed => {}
            SubscribeOutcome::Forbidden => session.watched_channel = None,
            SubscribeOutcome::Closed => return Ok(false),
        }
    }
    Ok(true)
}

async fn subscribe_all(
    ws: &mut WsStream,
    session: &SessionState<'_>,
    socket_id: &str,
) -> Result<bool, RealtimeError> {
    for sub in &session.config.subscriptions {
        for channel in sub.channel_names() {
            if matches!(
                subscribe_one(ws, session, &sub.subdomain, socket_id, &channel).await?,
                SubscribeOutcome::Closed
            ) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

pub(super) enum SubscribeOutcome {
    Subscribed,
    Forbidden,
    Closed,
}

const fn is_forbidden_auth_error(err: &ApiError) -> bool {
    matches!(err, ApiError::Unauthorized { status: 403, .. })
}

pub(super) async fn subscribe_one(
    ws: &mut WsStream,
    session: &SessionState<'_>,
    subdomain: &Subdomain,
    socket_id: &str,
    channel: &str,
) -> Result<SubscribeOutcome, RealtimeError> {
    let auth_result = tokio::select! {
        biased;
        () = session.tx.closed() => return Ok(SubscribeOutcome::Closed),
        res = session.api.authorize_broadcasting_channel(subdomain, socket_id, channel) => res,
    };
    match auth_result {
        Ok(auth) => {
            let payload = encode_subscribe(channel, &auth)?;
            ws.send(Message::Text(payload.into())).await?;
            Ok(SubscribeOutcome::Subscribed)
        }
        Err(err) if is_forbidden_auth_error(&err) => {
            warn!(%channel, error = %err, "broadcasting auth forbidden");
            if !send_event(
                session.tx,
                RealtimeEvent::Warning(format!("failed to authorize {channel}: {err}")),
            )
            .await
            {
                return Ok(SubscribeOutcome::Closed);
            }
            Ok(SubscribeOutcome::Forbidden)
        }
        Err(err) => Err(RealtimeError::Authorization(err)),
    }
}
