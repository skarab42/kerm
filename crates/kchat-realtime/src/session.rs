//! Async Pusher v7 session manager with handshake, channel auth, heartbeat, and reconnect.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use kchat_api::KchatClient;
use tokio::{
    net::TcpStream,
    sync::mpsc,
    time::{Instant, sleep, sleep_until},
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};
use tracing::{debug, warn};
use url::Url;

use crate::{
    RealtimeError,
    backoff::ReconnectBackoff,
    event::{ConnectionState, RealtimeEvent, classify_event_scope, normalize_event_name},
    protocol::{
        ConnectionEstablished, DEFAULT_ACTIVITY_TIMEOUT_SECS, IncomingFrame, WorkspaceSubscription,
        build_pusher_url, encode_ping, encode_pong, encode_subscribe,
    },
};

/// Default maximum time to wait for a `pusher:pong` reply after sending `pusher:ping`.
pub const DEFAULT_PONG_TIMEOUT: Duration = Duration::from_secs(30);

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
}

impl PusherConfig {
    /// Creates a production configuration for the given workspace subscriptions.
    #[must_use]
    pub const fn new(subscriptions: Vec<WorkspaceSubscription>) -> Self {
        Self {
            subscriptions,
            ws_url_override: None,
            pong_timeout: DEFAULT_PONG_TIMEOUT,
        }
    }
}

/// Runs the Pusher v7 real-time loop until `tx` is closed by the consumer.
///
/// Automatically reconnects with exponential backoff on network errors or heartbeat timeouts.
pub async fn run_session(
    api: &KchatClient,
    config: &PusherConfig,
    tx: &mpsc::Sender<RealtimeEvent>,
) {
    let mut backoff = ReconnectBackoff::default();

    while !tx.is_closed() {
        let _ = tx
            .send(RealtimeEvent::Connection(ConnectionState::Connecting))
            .await;

        if let Err(err) = run_single_connection(api, config, tx, &mut backoff).await {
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
    api: &KchatClient,
    config: &PusherConfig,
    tx: &mpsc::Sender<RealtimeEvent>,
    backoff: &mut ReconnectBackoff,
) -> Result<(), RealtimeError> {
    let url = build_pusher_url(config.ws_url_override.as_ref())?;
    let (mut ws, _) = connect_async(url.as_str()).await?;

    let established = await_handshake(&mut ws).await?;
    let activity_secs = established
        .activity_timeout
        .unwrap_or(DEFAULT_ACTIVITY_TIMEOUT_SECS)
        .max(10);

    backoff.reset();
    let _ = tx
        .send(RealtimeEvent::Connection(ConnectionState::Connected))
        .await;
    subscribe_all(&mut ws, api, config, &established.socket_id, tx).await?;

    pump_frames(
        &mut ws,
        Duration::from_secs(activity_secs),
        config.pong_timeout,
        tx,
    )
    .await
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
    api: &KchatClient,
    config: &PusherConfig,
    socket_id: &str,
    tx: &mpsc::Sender<RealtimeEvent>,
) -> Result<(), RealtimeError> {
    for sub in &config.subscriptions {
        for channel in sub.channel_names() {
            match api
                .authorize_broadcasting_channel(&sub.subdomain, socket_id, &channel)
                .await
            {
                Ok(auth) => {
                    let payload = encode_subscribe(&channel, &auth)?;
                    ws.send(Message::Text(payload.into())).await?;
                }
                Err(err) => {
                    warn!(channel = %channel, error = %err, "broadcasting auth failed");
                    let _ = tx
                        .send(RealtimeEvent::Warning(format!(
                            "failed to authorize {channel}: {err}"
                        )))
                        .await;
                }
            }
        }
    }
    Ok(())
}

async fn pump_frames(
    ws: &mut WsStream,
    activity_timeout: Duration,
    pong_timeout: Duration,
    tx: &mpsc::Sender<RealtimeEvent>,
) -> Result<(), RealtimeError> {
    let mut awaiting_pong = false;
    let mut deadline = Instant::now() + activity_timeout;

    loop {
        tokio::select! {
            () = tx.closed() => {
                let _ = ws.close(None).await;
                return Ok(());
            }
            () = sleep_until(deadline) => {
                if awaiting_pong {
                    return Err(RealtimeError::Protocol("pusher:pong timeout".to_owned()));
                }
                ws.send(Message::Text(encode_ping().into())).await?;
                awaiting_pong = true;
                deadline = Instant::now() + pong_timeout;
            }
            maybe_msg = ws.next() => {
                let Some(item) = maybe_msg else {
                    return Err(RealtimeError::Protocol("WebSocket stream ended".to_owned()));
                };
                if handle_ws_message(ws, item?, &mut awaiting_pong, tx).await? {
                    return Ok(());
                }
                if !awaiting_pong {
                    deadline = Instant::now() + activity_timeout;
                }
            }
        }
    }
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
        raw_name => {
            if let Some(scope) = classify_event_scope(raw_name) {
                let event = RealtimeEvent::Domain {
                    scope,
                    event_name: normalize_event_name(raw_name),
                    channel: frame.channel.clone(),
                    data: frame.parsed_data_value(),
                };
                let _ = tx.send(event).await;
            } else {
                debug!(event = raw_name, "ignoring unclassified Pusher event");
            }
        }
    }
    Ok(())
}
