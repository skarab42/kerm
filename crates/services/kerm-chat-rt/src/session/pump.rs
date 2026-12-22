//! Active WebSocket frame pump, heartbeat state machine, and command dispatch.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::{
    sync::mpsc::{self, error::TrySendError},
    time::{Instant, sleep_until},
};
use tokio_tungstenite::tungstenite::Message;
use tracing::{debug, warn};

use super::{RealtimeCommand, SessionState, WsStream, retry::SubscriptionRetryQueue};
use crate::{
    RealtimeError,
    event::{RealtimeEvent, domain_event_from_frame, presence_event_from_frame},
    protocol::{
        EVENT_CLIENT_USER_RECORDING, EVENT_CLIENT_USER_TYPING, EVENT_ERROR, EVENT_PING, EVENT_PONG,
        EVENT_SUBSCRIPTION_ERROR, EVENT_SUBSCRIPTION_SUCCEEDED, IncomingFrame,
        encode_client_typing, encode_ping, encode_pong,
    },
};

struct HeartbeatState {
    awaiting_pong: bool,
    cmd_open: bool,
    deadline: Instant,
    activity_timeout: Duration,
    pong_timeout: Duration,
    dropped_events: usize,
    retries: SubscriptionRetryQueue,
}

enum PumpSignal {
    Closed,
    Command(Option<RealtimeCommand>),
    Timer,
    Message(Option<Result<Message, tokio_tungstenite::tungstenite::Error>>),
}

pub(super) async fn pump_frames(
    ws: &mut WsStream,
    session: &mut SessionState<'_>,
    cmd_rx: &mut mpsc::Receiver<RealtimeCommand>,
    socket_id: &str,
    activity_timeout: Duration,
) -> Result<(), RealtimeError> {
    let mut hb = HeartbeatState {
        awaiting_pong: false,
        cmd_open: true,
        deadline: deadline_after(activity_timeout),
        activity_timeout,
        pong_timeout: session.config.pong_timeout,
        dropped_events: 0,
        retries: SubscriptionRetryQueue::default(),
    };

    while !pump_step(ws, session, cmd_rx, socket_id, &mut hb).await? {}
    Ok(())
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
        () = sleep_until(deadline) => PumpSignal::Timer,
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
    let timer_deadline = hb
        .retries
        .next_deadline()
        .map_or(hb.deadline, |retry_at| retry_at.min(hb.deadline));
    match next_pump_signal(ws, session.tx, cmd_rx, hb.cmd_open, timer_deadline).await {
        PumpSignal::Closed => {
            if let Err(err) = ws.close(None).await {
                debug!(error = %err, "Pusher WebSocket close failed during shutdown");
            }
            Ok(true)
        }
        PumpSignal::Command(Some(cmd)) => {
            handle_command(ws, session, socket_id, cmd, hb).await?;
            Ok(false)
        }
        PumpSignal::Command(None) => {
            hb.cmd_open = false;
            Ok(false)
        }
        PumpSignal::Timer => {
            handle_timer_tick(ws, session, socket_id, hb).await?;
            Ok(false)
        }
        PumpSignal::Message(msg) => handle_incoming_item(ws, msg, session, hb).await,
    }
}

async fn handle_timer_tick(
    ws: &mut WsStream,
    session: &mut SessionState<'_>,
    socket_id: &str,
    hb: &mut HeartbeatState,
) -> Result<(), RealtimeError> {
    let now = Instant::now();
    if hb.retries.next_deadline().is_some_and(|at| at <= now) {
        hb.retries
            .execute_due(ws, session, socket_id, &mut hb.dropped_events)
            .await?;
    }
    let _ = flush_lagged(session.tx, &mut hb.dropped_events);
    if hb.deadline <= now {
        handle_heartbeat_timeout(ws, hb).await?;
    }
    Ok(())
}

async fn handle_incoming_item(
    ws: &mut WsStream,
    maybe_msg: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>,
    session: &mut SessionState<'_>,
    hb: &mut HeartbeatState,
) -> Result<bool, RealtimeError> {
    let Some(item) = maybe_msg else {
        return Err(RealtimeError::Protocol("WebSocket stream ended".to_owned()));
    };
    let closed = handle_ws_message(ws, item?, session, hb).await?;
    if !hb.awaiting_pong {
        hb.deadline = deadline_after(hb.activity_timeout);
    }
    Ok(closed)
}

async fn send_ping_probe(ws: &mut WsStream, hb: &mut HeartbeatState) -> Result<(), RealtimeError> {
    ws.send(Message::Text(encode_ping().into())).await?;
    hb.awaiting_pong = true;
    hb.deadline = deadline_after(hb.pong_timeout);
    Ok(())
}

async fn handle_heartbeat_timeout(
    ws: &mut WsStream,
    hb: &mut HeartbeatState,
) -> Result<(), RealtimeError> {
    if hb.awaiting_pong {
        return Err(RealtimeError::Protocol(format!("{EVENT_PONG} timeout")));
    }
    send_ping_probe(ws, hb).await
}

pub(super) fn deadline_after(duration: Duration) -> Instant {
    let now = Instant::now();
    now.checked_add(duration).unwrap_or_else(|| {
        warn!(
            ?duration,
            "heartbeat timeout overflowed monotonic clock; clamping"
        );
        now + Duration::from_secs(super::MAX_ACTIVITY_TIMEOUT_SECS)
    })
}

async fn handle_command(
    ws: &mut WsStream,
    session: &mut SessionState<'_>,
    socket_id: &str,
    cmd: RealtimeCommand,
    hb: &mut HeartbeatState,
) -> Result<(), RealtimeError> {
    match cmd {
        RealtimeCommand::WatchChannel {
            subdomain,
            channel_id,
        } => {
            hb.retries
                .watch_and_schedule(
                    ws,
                    session,
                    (socket_id, subdomain, channel_id),
                    &mut hb.dropped_events,
                )
                .await?;
        }
        RealtimeCommand::SendTyping {
            channel_id,
            parent_id,
            user_id,
        } => {
            if session
                .watched_channel
                .as_ref()
                .is_some_and(|(_, id)| *id == channel_id)
            {
                session.client_event_seq = session.client_event_seq.wrapping_add(1).max(1);
                let payload =
                    encode_client_typing(channel_id, parent_id, user_id, session.client_event_seq)?;
                ws.send(Message::Text(payload.into())).await?;
            }
        }
        RealtimeCommand::Wake => {
            if !hb.awaiting_pong {
                send_ping_probe(ws, hb).await?;
            }
        }
    }
    Ok(())
}

async fn handle_ws_message(
    ws: &mut WsStream,
    msg: Message,
    session: &mut SessionState<'_>,
    hb: &mut HeartbeatState,
) -> Result<bool, RealtimeError> {
    match msg {
        Message::Text(text) => {
            handle_text_frame(ws, text.as_str(), session, hb).await?;
        }
        Message::Ping(payload) => ws.send(Message::Pong(payload)).await?,
        Message::Close(_) => return Ok(true),
        Message::Binary(_) | Message::Pong(_) | Message::Frame(_) => {}
    }
    Ok(false)
}

async fn handle_text_frame(
    ws: &mut WsStream,
    text: &str,
    session: &mut SessionState<'_>,
    hb: &mut HeartbeatState,
) -> Result<(), RealtimeError> {
    let frame: IncomingFrame = serde_json::from_str(text)?;
    match frame.event.as_str() {
        EVENT_PONG => {
            hb.awaiting_pong = false;
            let _ = flush_lagged(session.tx, &mut hb.dropped_events);
        }
        EVENT_PING => ws.send(Message::Text(encode_pong().into())).await?,
        EVENT_SUBSCRIPTION_SUCCEEDED => {
            if let Some(channel) = frame.channel {
                hb.retries.clear_channel(&channel);
                emit(
                    session.tx,
                    RealtimeEvent::Subscribed { channel },
                    &mut hb.dropped_events,
                );
            }
        }
        EVENT_SUBSCRIPTION_ERROR => {
            hb.retries
                .handle_subscription_error(&frame, session, &mut hb.dropped_events);
        }
        EVENT_ERROR => {
            emit(
                session.tx,
                RealtimeEvent::Warning(format!("Pusher server error: {:?}", frame.data)),
                &mut hb.dropped_events,
            );
        }
        EVENT_CLIENT_USER_TYPING | EVENT_CLIENT_USER_RECORDING => {
            match presence_event_from_frame(&frame) {
                Ok(event) => emit(session.tx, event, &mut hb.dropped_events),
                Err(err) => {
                    debug!(error = %err, event = %frame.event, "failed to decode presence client frame");
                }
            }
        }
        _ => {
            if let Some(event) = domain_event_from_frame(&frame) {
                emit(session.tx, event, &mut hb.dropped_events);
            } else {
                debug!(event = %frame.event, "ignoring unclassified Pusher event");
            }
        }
    }
    Ok(())
}

const fn requires_resync_if_dropped(event: &RealtimeEvent) -> bool {
    matches!(
        event,
        RealtimeEvent::Domain { .. } | RealtimeEvent::Subscribed { .. }
    )
}

fn record_drop(event: &RealtimeEvent, dropped_events: &mut usize) {
    if requires_resync_if_dropped(event) {
        *dropped_events = dropped_events.saturating_add(1);
    }
    warn!(
        dropped = *dropped_events,
        "dropped realtime event (consumer backlog)"
    );
}

fn flush_lagged(tx: &mpsc::Sender<RealtimeEvent>, dropped_events: &mut usize) -> bool {
    if *dropped_events == 0 {
        return true;
    }
    match tx.try_send(RealtimeEvent::Lagged {
        dropped: *dropped_events,
    }) {
        Ok(()) => {
            *dropped_events = 0;
            true
        }
        Err(TrySendError::Full(_)) => false,
        Err(TrySendError::Closed(_)) => {
            debug!("realtime consumer channel closed; dropping lagged notification");
            false
        }
    }
}

/// Delivers a realtime event without blocking the WebSocket pump so a slow consumer never stalls
/// heartbeats. Dropped non-ephemeral events trigger [`RealtimeEvent::Lagged`] once capacity frees
/// up (including on heartbeat ticks and pongs).
pub(super) fn emit(
    tx: &mpsc::Sender<RealtimeEvent>,
    event: RealtimeEvent,
    dropped_events: &mut usize,
) {
    if !flush_lagged(tx, dropped_events) {
        if !tx.is_closed() {
            record_drop(&event, dropped_events);
        }
        return;
    }
    match tx.try_send(event) {
        Ok(()) => {}
        Err(TrySendError::Full(dropped)) => record_drop(&dropped, dropped_events),
        Err(TrySendError::Closed(_)) => {
            debug!("realtime consumer channel closed; dropping event");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use futures_util::StreamExt;
    use kerm_chat_api::{BearerToken, ChatClient};
    use tokio::{net::TcpListener, sync::mpsc};
    use tokio_tungstenite::{accept_async, connect_async};
    use uuid::Uuid;

    use super::{
        HeartbeatState, SubscriptionRetryQueue, WsStream, deadline_after, emit, handle_text_frame,
        pump_step,
    };
    use crate::{
        event::{EventScope, RealtimeEvent},
        session::{PusherConfig, SessionState},
    };

    async fn loopback_ws_client()
    -> Result<(WsStream, tokio::task::JoinHandle<()>), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let server = tokio::spawn(async move {
            if let Ok((stream, _)) = listener.accept().await
                && let Ok(mut ws) = accept_async(stream).await
            {
                while ws.next().await.is_some() {}
            }
        });
        let (ws, _) = connect_async(format!("ws://{addr}")).await?;
        Ok((ws, server))
    }

    fn overflow_once(tx: &mpsc::Sender<RealtimeEvent>, dropped: &mut usize) {
        emit(
            tx,
            RealtimeEvent::Subscribed {
                channel: "private-a".to_owned(),
            },
            dropped,
        );
        emit(
            tx,
            RealtimeEvent::Domain {
                scope: EventScope::Posts,
                event_name: "posted".to_owned(),
                channel: None,
                data: None,
            },
            dropped,
        );
    }

    #[tokio::test(start_paused = true)]
    async fn heartbeat_tick_flushes_lagged_after_backlog_burst_without_new_domain_frames()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut ws, server) = loopback_ws_client().await?;
        let api = ChatClient::new(&BearerToken::parse("ik_pump_test_token")?)?;
        let config = PusherConfig::new(Vec::new());
        let (tx, mut rx) = mpsc::channel(1);
        let (_cmd_tx, mut cmd_rx) = mpsc::channel(1);
        let mut session = SessionState {
            api: &api,
            config: &config,
            tx: &tx,
            watched_channel: None,
            client_event_seq: 0,
        };
        let activity_timeout = Duration::from_secs(10);
        let mut hb = HeartbeatState {
            awaiting_pong: false,
            cmd_open: true,
            deadline: deadline_after(activity_timeout),
            activity_timeout,
            pong_timeout: Duration::from_secs(5),
            dropped_events: 0,
            retries: SubscriptionRetryQueue::default(),
        };

        overflow_once(&tx, &mut hb.dropped_events);
        assert_eq!(hb.dropped_events, 1);
        assert!(rx.try_recv().is_ok());

        tokio::time::advance(activity_timeout).await;
        let closed = pump_step(&mut ws, &mut session, &mut cmd_rx, "1.1", &mut hb).await?;
        assert!(!closed);
        assert!(hb.awaiting_pong);
        assert_eq!(hb.dropped_events, 0);
        assert!(matches!(
            rx.try_recv(),
            Ok(RealtimeEvent::Lagged { dropped: 1 })
        ));

        server.abort();
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn pong_frame_flushes_lagged_after_backlog_burst()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut ws, server) = loopback_ws_client().await?;
        let api = ChatClient::new(&BearerToken::parse("ik_pump_test_token")?)?;
        let config = PusherConfig::new(Vec::new());
        let (tx, mut rx) = mpsc::channel(1);
        let mut session = SessionState {
            api: &api,
            config: &config,
            tx: &tx,
            watched_channel: None,
            client_event_seq: 0,
        };
        let mut hb = HeartbeatState {
            awaiting_pong: true,
            cmd_open: true,
            deadline: deadline_after(Duration::from_secs(10)),
            activity_timeout: Duration::from_secs(10),
            pong_timeout: Duration::from_secs(5),
            dropped_events: 0,
            retries: SubscriptionRetryQueue::default(),
        };

        overflow_once(&tx, &mut hb.dropped_events);
        assert_eq!(hb.dropped_events, 1);
        assert!(rx.try_recv().is_ok());

        handle_text_frame(
            &mut ws,
            r#"{"event":"pusher:pong","data":"{}"}"#,
            &mut session,
            &mut hb,
        )
        .await?;
        assert!(!hb.awaiting_pong);
        assert_eq!(hb.dropped_events, 0);
        assert!(matches!(
            rx.try_recv(),
            Ok(RealtimeEvent::Lagged { dropped: 1 })
        ));

        server.abort();
        Ok(())
    }

    #[test]
    fn deadline_after_clamps_overflowing_durations_without_panicking() {
        let _ = deadline_after(Duration::MAX);
    }

    #[test]
    fn emit_tracks_dropped_domain_events_and_notifies_lagged_once_space_frees() {
        let (tx, mut rx) = mpsc::channel(1);
        let mut dropped = 0;

        emit(
            &tx,
            RealtimeEvent::Subscribed {
                channel: "private-a".to_owned(),
            },
            &mut dropped,
        );
        for ephemeral in [
            RealtimeEvent::Typing {
                channel_id: Uuid::from_u128(1),
                parent_id: None,
                user_id: Uuid::from_u128(2),
            },
            RealtimeEvent::Recording {
                channel_id: Uuid::from_u128(1),
                parent_id: None,
                user_id: Uuid::from_u128(3),
            },
        ] {
            emit(&tx, ephemeral, &mut dropped);
        }
        assert_eq!(
            dropped, 0,
            "ephemeral typing/recording drops must not trigger resync"
        );

        emit(
            &tx,
            RealtimeEvent::Domain {
                scope: EventScope::Posts,
                event_name: "posted".to_owned(),
                channel: None,
                data: None,
            },
            &mut dropped,
        );
        assert_eq!(dropped, 1);

        // Drain the queued event, then emit another: Lagged must be delivered first.
        assert!(rx.try_recv().is_ok());
        emit(
            &tx,
            RealtimeEvent::Warning("after".to_owned()),
            &mut dropped,
        );
        assert_eq!(dropped, 0);
        assert!(matches!(
            rx.try_recv(),
            Ok(RealtimeEvent::Lagged { dropped: 1 })
        ));
    }
}
