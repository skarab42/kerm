//! Active WebSocket frame pump, heartbeat state machine, and command dispatch.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::{
    sync::mpsc::{self, error::TrySendError},
    time::{Instant, sleep_until},
};
use tokio_tungstenite::tungstenite::Message;
use tracing::{debug, warn};

use super::{
    RealtimeCommand, SessionState, SubscribeOutcome, WsStream, auth_warning, subscribe_one,
};
use crate::{
    RealtimeError,
    event::{RealtimeEvent, classify_event_scope, normalize_event_name},
    protocol::{
        EVENT_CLIENT_USER_TYPING, EVENT_ERROR, EVENT_PING, EVENT_PONG,
        EVENT_SUBSCRIPTION_SUCCEEDED, IncomingFrame, TypingPayload, encode_client_typing,
        encode_ping, encode_pong, encode_unsubscribe, presence_channel_name,
    },
};

struct HeartbeatState {
    awaiting_pong: bool,
    cmd_open: bool,
    deadline: Instant,
    activity_timeout: Duration,
    pong_timeout: Duration,
    dropped_events: usize,
}

enum PumpSignal {
    Closed,
    Command(Option<RealtimeCommand>),
    Heartbeat,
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
            if let Err(err) = ws.close(None).await {
                debug!(error = %err, "Pusher WebSocket close failed during shutdown");
            }
            Ok(true)
        }
        PumpSignal::Command(Some(cmd)) => {
            handle_command(ws, session, socket_id, cmd, &mut hb.dropped_events).await?;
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
    let closed =
        handle_ws_message(ws, item?, &mut hb.awaiting_pong, tx, &mut hb.dropped_events).await?;
    if !hb.awaiting_pong {
        hb.deadline = deadline_after(hb.activity_timeout);
    }
    Ok(closed)
}

async fn handle_heartbeat_timeout(
    ws: &mut WsStream,
    awaiting_pong: &mut bool,
    pong_timeout: Duration,
) -> Result<Instant, RealtimeError> {
    if *awaiting_pong {
        return Err(RealtimeError::Protocol(format!("{EVENT_PONG} timeout")));
    }
    ws.send(Message::Text(encode_ping().into())).await?;
    *awaiting_pong = true;
    Ok(deadline_after(pong_timeout))
}

fn deadline_after(duration: Duration) -> Instant {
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
    dropped_events: &mut usize,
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
                session.watched_channel = None;
            }
            let ch = presence_channel_name(channel_id);
            match subscribe_one(ws, session, &subdomain, socket_id, &ch).await {
                Ok(SubscribeOutcome::Subscribed) => {
                    session.watched_channel = Some((subdomain, channel_id));
                }
                Ok(SubscribeOutcome::Forbidden(err)) => {
                    emit(session.tx, auth_warning(&ch, &err), dropped_events);
                }
                Ok(SubscribeOutcome::Closed) => {}
                Err(RealtimeError::Authorization(err)) => {
                    warn!(channel = %ch, error = %err, "broadcasting auth failed");
                    emit(session.tx, auth_warning(&ch, &err), dropped_events);
                }
                Err(err) => return Err(err),
            }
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
    dropped_events: &mut usize,
) -> Result<bool, RealtimeError> {
    match msg {
        Message::Text(text) => {
            handle_text_frame(ws, text.as_str(), awaiting_pong, tx, dropped_events).await?;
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
    awaiting_pong: &mut bool,
    tx: &mpsc::Sender<RealtimeEvent>,
    dropped_events: &mut usize,
) -> Result<(), RealtimeError> {
    let frame: IncomingFrame = serde_json::from_str(text)?;
    match frame.event.as_str() {
        EVENT_PONG => *awaiting_pong = false,
        EVENT_PING => ws.send(Message::Text(encode_pong().into())).await?,
        EVENT_SUBSCRIPTION_SUCCEEDED => {
            if let Some(channel) = frame.channel {
                emit(tx, RealtimeEvent::Subscribed { channel }, dropped_events);
            }
        }
        EVENT_ERROR => {
            emit(
                tx,
                RealtimeEvent::Warning(format!("Pusher server error: {:?}", frame.data)),
                dropped_events,
            );
        }
        EVENT_CLIENT_USER_TYPING => match TypingPayload::from_frame(&frame) {
            Ok(typing) => emit(
                tx,
                RealtimeEvent::Typing {
                    channel_id: typing.channel_id,
                    user_id: typing.user_id,
                },
                dropped_events,
            ),
            Err(err) => {
                debug!(error = %err, event = EVENT_CLIENT_USER_TYPING, "failed to decode typing frame");
            }
        },
        _ => dispatch_domain_event(&frame, tx, dropped_events),
    }
    Ok(())
}

const fn requires_resync_if_dropped(event: &RealtimeEvent) -> bool {
    matches!(
        event,
        RealtimeEvent::Domain { .. } | RealtimeEvent::Subscribed { .. }
    )
}

/// Delivers a realtime event without ever blocking the WebSocket pump. A slow UI consumer must
/// never stall frame pumping: missed heartbeats make Pusher drop the connection, and each
/// reconnect triggers an API resync, which under load self-sustains into a reconnect storm.
///
/// If non-ephemeral events are dropped while the channel is full, a [`RealtimeEvent::Lagged`]
/// notification is emitted as soon as capacity frees up so the consumer can resynchronize.
fn emit(tx: &mpsc::Sender<RealtimeEvent>, event: RealtimeEvent, dropped_events: &mut usize) {
    if *dropped_events > 0 {
        match tx.try_send(RealtimeEvent::Lagged {
            dropped: *dropped_events,
        }) {
            Ok(()) => *dropped_events = 0,
            Err(TrySendError::Full(_)) => {
                if requires_resync_if_dropped(&event) {
                    *dropped_events = dropped_events.saturating_add(1);
                }
                warn!(
                    dropped = *dropped_events,
                    "dropped realtime event (consumer backlog)"
                );
                return;
            }
            Err(TrySendError::Closed(_)) => {
                debug!("realtime consumer channel closed; dropping event");
                return;
            }
        }
    }
    match tx.try_send(event) {
        Ok(()) => {}
        Err(TrySendError::Full(dropped)) => {
            if requires_resync_if_dropped(&dropped) {
                *dropped_events = dropped_events.saturating_add(1);
            }
            warn!(
                dropped = *dropped_events,
                "dropped realtime event (consumer backlog)"
            );
        }
        Err(TrySendError::Closed(_)) => {
            debug!("realtime consumer channel closed; dropping event");
        }
    }
}

fn dispatch_domain_event(
    frame: &IncomingFrame,
    tx: &mpsc::Sender<RealtimeEvent>,
    dropped_events: &mut usize,
) {
    if let Some(scope) = classify_event_scope(&frame.event) {
        let event = RealtimeEvent::Domain {
            scope,
            event_name: normalize_event_name(&frame.event),
            channel: frame.channel.clone(),
            data: frame.parsed_data_value(),
        };
        emit(tx, event, dropped_events);
    } else {
        debug!(event = %frame.event, "ignoring unclassified Pusher event");
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::sync::mpsc;
    use uuid::Uuid;

    use super::{deadline_after, emit};
    use crate::event::{EventScope, RealtimeEvent};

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
        emit(
            &tx,
            RealtimeEvent::Typing {
                channel_id: Uuid::from_u128(1),
                user_id: Uuid::from_u128(2),
            },
            &mut dropped,
        );
        assert_eq!(dropped, 0, "ephemeral typing drops must not trigger resync");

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
