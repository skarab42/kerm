//! Pusher v7 loopback WebSocket server with channel subscriptions and live event fanout.

use std::{
    collections::HashSet,
    sync::atomic::{AtomicU64, Ordering},
};

use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    net::TcpStream,
    sync::{broadcast, watch},
};
use tokio_tungstenite::{WebSocketStream, accept_async, tungstenite::Message};

use crate::store::{DemoStore, PusherBroadcast};

static NEXT_CONN_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Deserialize)]
struct ClientFrame {
    event: String,
    #[serde(default)]
    channel: Option<String>,
    #[serde(default)]
    data: Option<Value>,
}

pub(crate) async fn handle_ws_connection(
    stream: TcpStream,
    store: DemoStore,
    shutdown: watch::Receiver<bool>,
) {
    let mut ws = match accept_async(stream).await {
        Ok(ws) => ws,
        Err(err) => {
            tracing::debug!(error = %err, "demo WS handshake failed");
            return;
        }
    };
    let conn_id = NEXT_CONN_ID.fetch_add(1, Ordering::Relaxed);
    if !send_connection_established(&mut ws, conn_id).await {
        return;
    }
    run_ws_loop(&mut ws, &store, shutdown).await;
}

async fn run_ws_loop(
    ws: &mut WebSocketStream<TcpStream>,
    store: &DemoStore,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut subscribed = HashSet::new();
    let mut events_rx = store.subscribe_events();
    let mut open = !*shutdown.borrow();
    while open {
        open = tokio::select! {
            biased;
            changed = shutdown.changed() => close_on_shutdown(ws, &shutdown, changed.is_err()).await,
            event = events_rx.recv() => forward_broadcast(ws, event, &subscribed).await,
            incoming = ws.next() => handle_incoming_frame(ws, incoming, &mut subscribed, store).await,
        };
    }
}

async fn close_on_shutdown(
    ws: &mut WebSocketStream<TcpStream>,
    shutdown: &watch::Receiver<bool>,
    sender_closed: bool,
) -> bool {
    if sender_closed || *shutdown.borrow() {
        if let Err(err) = ws.close(None).await {
            tracing::debug!(error = %err, "demo WS close failed during shutdown");
        }
        return false;
    }
    true
}

async fn send_ws(ws: &mut WebSocketStream<TcpStream>, msg: Message) -> bool {
    if let Err(err) = ws.send(msg).await {
        tracing::debug!(error = %err, "demo WS send failed");
        return false;
    }
    true
}

async fn send_connection_established(ws: &mut WebSocketStream<TcpStream>, conn_id: u64) -> bool {
    let inner = json!({
        "socket_id": format!("1001.{conn_id}"),
        "activity_timeout": 120,
    })
    .to_string();
    let frame = json!({
        "event": "pusher:connection_established",
        "data": inner,
    })
    .to_string();
    send_ws(ws, Message::Text(frame.into())).await
}

async fn forward_broadcast(
    ws: &mut WebSocketStream<TcpStream>,
    event: Result<PusherBroadcast, broadcast::error::RecvError>,
    subscribed: &HashSet<String>,
) -> bool {
    let msg = match event {
        Ok(msg) => msg,
        Err(broadcast::error::RecvError::Lagged(skipped)) => {
            tracing::debug!(skipped, "demo WS subscriber lagged");
            return true;
        }
        Err(broadcast::error::RecvError::Closed) => return false,
    };
    if !subscribed.contains(&msg.channel) {
        return true;
    }
    let frame = json!({
        "event": msg.event,
        "channel": msg.channel,
        "data": msg.data.to_string(),
    })
    .to_string();
    send_ws(ws, Message::Text(frame.into())).await
}

async fn handle_incoming_frame(
    ws: &mut WebSocketStream<TcpStream>,
    incoming: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>,
    subscribed: &mut HashSet<String>,
    store: &DemoStore,
) -> bool {
    let msg = match incoming {
        Some(Ok(msg)) => msg,
        Some(Err(err)) => {
            tracing::debug!(error = %err, "demo WS receive failed");
            return false;
        }
        None => return false,
    };
    match msg {
        Message::Text(text) => dispatch_client_text(ws, text.as_str(), subscribed, store).await,
        Message::Ping(payload) => send_ws(ws, Message::Pong(payload)).await,
        Message::Close(_) => false,
        Message::Binary(_) | Message::Pong(_) | Message::Frame(_) => true,
    }
}

async fn dispatch_client_text(
    ws: &mut WebSocketStream<TcpStream>,
    text: &str,
    subscribed: &mut HashSet<String>,
    store: &DemoStore,
) -> bool {
    let frame: ClientFrame = match serde_json::from_str(text) {
        Ok(frame) => frame,
        Err(err) => {
            tracing::debug!(error = %err, "ignoring malformed client Pusher frame");
            return true;
        }
    };
    match frame.event.as_str() {
        "pusher:ping" => {
            let pong = r#"{"event":"pusher:pong","data":{}}"#;
            send_ws(ws, Message::Text(pong.into())).await
        }
        "pusher:subscribe" => handle_subscribe(ws, frame.data.as_ref(), subscribed).await,
        "pusher:unsubscribe" => {
            if let Some(ch) = extract_channel_from_data(frame.data.as_ref()) {
                subscribed.remove(&ch);
            }
            true
        }
        "client-user_typing" => {
            if let (Some(channel), Some(data)) = (frame.channel, frame.data) {
                store.broadcast(PusherBroadcast {
                    channel,
                    event: "client-user_typing".to_owned(),
                    data,
                });
            }
            true
        }
        _ => true,
    }
}

async fn handle_subscribe(
    ws: &mut WebSocketStream<TcpStream>,
    data: Option<&Value>,
    subscribed: &mut HashSet<String>,
) -> bool {
    let Some(channel) = extract_channel_from_data(data) else {
        return true;
    };
    subscribed.insert(channel.clone());
    let ack = json!({
        "event": "pusher_internal:subscription_succeeded",
        "channel": channel,
        "data": "{}",
    })
    .to_string();
    send_ws(ws, Message::Text(ack.into())).await
}

fn extract_channel_from_data(data: Option<&Value>) -> Option<String> {
    let val = data?;
    val.get("channel")
        .and_then(Value::as_str)
        .map(str::to_owned)
}
