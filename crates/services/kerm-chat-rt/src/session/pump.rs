//! Active WebSocket frame pump, heartbeat state machine, and command dispatch.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::{
    sync::mpsc,
    time::{Instant, sleep_until},
};
use tokio_tungstenite::tungstenite::Message;
use tracing::{debug, warn};

use super::{RealtimeCommand, SessionState, SubscribeOutcome, WsStream, subscribe_one};
use crate::{
    RealtimeError,
    event::{RealtimeEvent, classify_event_scope, normalize_event_name},
    protocol::{
        IncomingFrame, TypingPayload, encode_client_typing, encode_ping, encode_pong,
        encode_unsubscribe, presence_channel_name,
    },
};

struct HeartbeatState {
    awaiting_pong: bool,
    cmd_open: bool,
    deadline: Instant,
    activity_timeout: Duration,
    pong_timeout: Duration,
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
        deadline: Instant::now() + activity_timeout,
        activity_timeout,
        pong_timeout: session.config.pong_timeout,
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
                session.watched_channel = None;
            }
            let ch = presence_channel_name(channel_id);
            match subscribe_one(ws, session, &subdomain, socket_id, &ch).await {
                Ok(SubscribeOutcome::Subscribed) => {
                    session.watched_channel = Some((subdomain, channel_id));
                }
                Ok(SubscribeOutcome::Forbidden | SubscribeOutcome::Closed) => {}
                Err(RealtimeError::Authorization(err)) => {
                    warn!(channel = %ch, error = %err, "broadcasting auth failed");
                    let _ = session
                        .tx
                        .send(RealtimeEvent::Warning(format!(
                            "failed to authorize {ch}: {err}"
                        )))
                        .await;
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
                emit(tx, RealtimeEvent::Subscribed { channel });
            }
        }
        "pusher:error" => {
            emit(
                tx,
                RealtimeEvent::Warning(format!("Pusher server error: {:?}", frame.data)),
            );
        }
        "client-user_typing" => {
            if let Ok(typing) = TypingPayload::from_frame(&frame) {
                emit(
                    tx,
                    RealtimeEvent::Typing {
                        channel_id: typing.channel_id,
                        user_id: typing.user_id,
                    },
                );
            }
        }
        _ => dispatch_domain_event(&frame, tx),
    }
    Ok(())
}

/// Delivers a realtime event without ever blocking the WebSocket pump. A slow UI consumer must
/// never stall frame pumping: missed heartbeats make Pusher drop the connection, and each
/// reconnect triggers an API resync, which under load self-sustains into a reconnect storm.
fn emit(tx: &mpsc::Sender<RealtimeEvent>, event: RealtimeEvent) {
    if let Err(err) = tx.try_send(event) {
        warn!(error = %err, "dropped realtime event (consumer backlog)");
    }
}

fn dispatch_domain_event(frame: &IncomingFrame, tx: &mpsc::Sender<RealtimeEvent>) {
    if let Some(scope) = classify_event_scope(&frame.event) {
        let event = RealtimeEvent::Domain {
            scope,
            event_name: normalize_event_name(&frame.event),
            channel: frame.channel.clone(),
            data: frame.parsed_data_value(),
        };
        emit(tx, event);
    } else {
        debug!(event = %frame.event, "ignoring unclassified Pusher event");
    }
}
