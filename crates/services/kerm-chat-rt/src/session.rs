//! Async Pusher v7 session manager with handshake, channel auth, heartbeat, and reconnect.

mod pump;
mod retry;
mod subscribe;

use std::time::Duration;

use futures_util::StreamExt;
use kerm_chat_api::{ChatClient, Subdomain};
use tokio::{net::TcpStream, sync::mpsc, time::sleep};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};
use tracing::warn;
use url::Url;
use uuid::Uuid;

use self::{
    pump::{deadline_after, pump_frames},
    subscribe::{resubscribe_watched_channel, subscribe_all},
};
use crate::{
    RealtimeError,
    backoff::ReconnectBackoff,
    event::{ConnectionState, RealtimeEvent},
    protocol::{
        ConnectionEstablished, DEFAULT_ACTIVITY_TIMEOUT_SECS, EVENT_CONNECTION_ESTABLISHED,
        IncomingFrame, WorkspaceSubscription, build_pusher_url,
    },
};

/// Default maximum time to wait for a `pusher:pong` reply after sending `pusher:ping`.
pub const DEFAULT_PONG_TIMEOUT: Duration = Duration::from_secs(30);

/// Default maximum time to wait for WebSocket connect and `pusher:connection_established`.
pub const DEFAULT_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);

/// Minimum healthy session uptime required before resetting reconnect backoff.
pub const DEFAULT_MIN_STABLE_UPTIME: Duration = Duration::from_secs(5);

/// Default delay before retrying a failed channel subscription or transient `watch_channel` auth.
pub const DEFAULT_SUBSCRIPTION_RETRY_DELAY: Duration = Duration::from_secs(2);

/// Default maximum retry attempts per channel per connection before giving up.
pub const DEFAULT_MAX_SUBSCRIPTION_RETRIES: u32 = 3;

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
    /// Delay before retrying a failed channel subscription or transient `watch_channel` auth.
    pub subscription_retry_delay: Duration,
    /// Maximum retry attempts per channel per connection before stopping.
    pub max_subscription_retries: u32,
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
            subscription_retry_delay: DEFAULT_SUBSCRIPTION_RETRY_DELAY,
            max_subscription_retries: DEFAULT_MAX_SUBSCRIPTION_RETRIES,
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
        /// Optional root post UUID when typing inside a thread (`None` for top-level channel typing).
        parent_id: Option<Uuid>,
        /// Local user's team-scoped UUID.
        user_id: Uuid,
    },
    /// Interrupt reconnect backoff immediately or probe an active connection with `pusher:ping`.
    ///
    /// Intended for post-OS-sleep or network-resume recovery so half-open TCP connections are
    /// detected within `pong_timeout` instead of waiting for the full `activity_timeout`.
    Wake,
}

pub(super) struct SessionState<'a> {
    pub(super) api: &'a ChatClient,
    pub(super) config: &'a PusherConfig,
    pub(super) tx: &'a mpsc::Sender<RealtimeEvent>,
    pub(super) watched_channel: Option<(Subdomain, Uuid)>,
    pub(super) client_event_seq: u32,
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
        client_event_seq: 0,
    };

    while send_event(tx, RealtimeEvent::Connection(ConnectionState::Connecting)).await {
        if let Err(err) = run_single_connection(&mut session, cmd_rx, &mut backoff).await
            && !report_session_error(tx, &err).await
        {
            break;
        }
        if !wait_reconnect_delay(&mut backoff, &mut session, cmd_rx).await {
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

const fn delay_secs_ceil(delay: Duration) -> u64 {
    if delay.subsec_nanos() > 0 {
        delay.as_secs().saturating_add(1)
    } else {
        delay.as_secs()
    }
}

async fn wait_reconnect_delay(
    backoff: &mut ReconnectBackoff,
    session: &mut SessionState<'_>,
    cmd_rx: &mut mpsc::Receiver<RealtimeCommand>,
) -> bool {
    if session.tx.is_closed() {
        return false;
    }

    let (attempt, delay) = backoff.next_delay();
    if !send_event(
        session.tx,
        RealtimeEvent::Connection(ConnectionState::Reconnecting {
            attempt,
            delay_secs: delay_secs_ceil(delay),
        }),
    )
    .await
    {
        return false;
    }

    let deadline = deadline_after(delay);
    let mut cmd_open = true;
    loop {
        tokio::select! {
            biased;
            () = session.tx.closed() => return false,
            () = tokio::time::sleep_until(deadline) => return true,
            cmd = cmd_rx.recv(), if cmd_open => match cmd {
                Some(RealtimeCommand::Wake) => {
                    backoff.reset();
                    return true;
                }
                Some(RealtimeCommand::WatchChannel { subdomain, channel_id }) => {
                    session.watched_channel = Some((subdomain, channel_id));
                }
                Some(RealtimeCommand::SendTyping { .. }) => {}
                None => cmd_open = false,
            },
        }
    }
}

async fn run_single_connection(
    session: &mut SessionState<'_>,
    cmd_rx: &mut mpsc::Receiver<RealtimeCommand>,
    backoff: &mut ReconnectBackoff,
) -> Result<(), RealtimeError> {
    kerm_core::ensure_rustls_provider();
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

    let _socket_id_guard = SocketIdClearGuard::activate(session.api, &established.socket_id);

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
            if frame.event == EVENT_CONNECTION_ESTABLISHED {
                return frame.decode_data();
            }
            return Err(RealtimeError::Protocol(format!(
                "expected {EVENT_CONNECTION_ESTABLISHED}, got {}",
                frame.event
            )));
        }
    }

    Err(RealtimeError::Protocol(format!(
        "WebSocket closed before {EVENT_CONNECTION_ESTABLISHED}"
    )))
}

struct SocketIdClearGuard<'a> {
    api: &'a ChatClient,
    expected: String,
}

impl<'a> SocketIdClearGuard<'a> {
    fn activate(api: &'a ChatClient, socket_id: &str) -> Self {
        api.set_socket_id(Some(socket_id));
        Self {
            api,
            expected: socket_id.to_owned(),
        }
    }
}

impl Drop for SocketIdClearGuard<'_> {
    fn drop(&mut self) {
        self.api.clear_socket_id_if(&self.expected);
    }
}
