//! RFC 7395 XMPP-over-WebSocket connection handler for `kerm-meet-demo`.

use std::sync::atomic::{AtomicU64, Ordering};

use futures_util::{SinkExt, StreamExt};
use tokio::{
    net::TcpStream,
    sync::{mpsc, watch},
};
use tokio_tungstenite::{
    WebSocketStream, accept_hdr_async,
    tungstenite::{
        Message,
        handshake::server::{Request, Response},
        http::header::{HeaderValue, SEC_WEBSOCKET_PROTOCOL},
    },
};

use crate::{
    protocol::{
        ClientPresence, ClientStanza, build_bind_result, build_conference_result,
        build_extdisco_result, build_iq_result, build_sasl_success, build_stream_close,
        build_stream_features, build_stream_open, parse_client_stanza,
    },
    room::{ClientTarget, RoomBroker},
};

const OUTBOUND_QUEUE_CAPACITY: usize = 256;
static NEXT_CLIENT_ID: AtomicU64 = AtomicU64::new(1);

struct ClientSession {
    client_id: u64,
    domain: String,
    authenticated: bool,
    joined: Option<(String, String)>,
    outbound_tx: mpsc::Sender<String>,
    broker: RoomBroker,
}

impl ClientSession {
    fn new(client_id: u64, outbound_tx: mpsc::Sender<String>, broker: RoomBroker) -> Self {
        Self {
            client_id,
            domain: "kmeet.infomaniak.com".to_owned(),
            authenticated: false,
            joined: None,
            outbound_tx,
            broker,
        }
    }

    fn leave_if_joined(&mut self) {
        if let Some((room_jid, endpoint_id)) = self.joined.take() {
            let target = ClientTarget {
                room_jid: &room_jid,
                endpoint_id: &endpoint_id,
                client_id: self.client_id,
            };
            self.broker.leave(&target);
        }
    }
}

pub(crate) async fn handle_connection(
    stream: TcpStream,
    broker: RoomBroker,
    shutdown: watch::Receiver<bool>,
) {
    let mut ws = match accept_hdr_async(stream, |req: &Request, resp: Response| {
        Ok(echo_xmpp_subprotocol(req, resp))
    })
    .await
    {
        Ok(ws) => ws,
        Err(err) => {
            tracing::debug!(error = %err, "meet demo WebSocket upgrade failed");
            return;
        }
    };

    let client_id = NEXT_CLIENT_ID.fetch_add(1, Ordering::Relaxed);
    let (outbound_tx, outbound_rx) = mpsc::channel(OUTBOUND_QUEUE_CAPACITY);
    let mut session = ClientSession::new(client_id, outbound_tx, broker);
    pump_connection(&mut ws, &mut session, outbound_rx, shutdown).await;
    session.leave_if_joined();
}

fn echo_xmpp_subprotocol(req: &Request, mut resp: Response) -> Response {
    let requests_xmpp = req
        .headers()
        .get_all(SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .filter_map(|val| val.to_str().ok())
        .flat_map(|val| val.split(','))
        .any(|proto| proto.trim().eq_ignore_ascii_case("xmpp"));
    if requests_xmpp {
        resp.headers_mut()
            .insert(SEC_WEBSOCKET_PROTOCOL, HeaderValue::from_static("xmpp"));
    }
    resp
}

async fn pump_connection(
    ws: &mut WebSocketStream<TcpStream>,
    session: &mut ClientSession,
    mut outbound_rx: mpsc::Receiver<String>,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut open = !*shutdown.borrow();
    while open {
        open = pump_step(ws, session, &mut outbound_rx, &mut shutdown).await;
    }
    if *shutdown.borrow() {
        close_cleanly(ws).await;
    }
}

async fn pump_step(
    ws: &mut WebSocketStream<TcpStream>,
    session: &mut ClientSession,
    outbound_rx: &mut mpsc::Receiver<String>,
    shutdown: &mut watch::Receiver<bool>,
) -> bool {
    if *shutdown.borrow() {
        return false;
    }
    tokio::select! {
        biased;
        changed = shutdown.changed() => changed.is_ok() && !*shutdown.borrow(),
        queued = outbound_rx.recv() => queued.is_some() && send_stanzas(ws, queued).await,
        incoming = ws.next() => handle_frame(ws, session, incoming).await,
    }
}

async fn close_cleanly(ws: &mut WebSocketStream<TcpStream>) {
    if let Err(err) = ws.send(Message::Text(build_stream_close().into())).await {
        tracing::debug!(error = %err, "failed to send XMPP close on shutdown");
    }
    if let Err(err) = ws.close(None).await {
        tracing::debug!(error = %err, "failed to close meet demo WebSocket");
    }
}

async fn send_stanzas(
    ws: &mut WebSocketStream<TcpStream>,
    stanzas: impl IntoIterator<Item = String>,
) -> bool {
    for stanza in stanzas {
        if let Err(err) = ws.send(Message::Text(stanza.into())).await {
            tracing::debug!(error = %err, "meet demo WebSocket stanza send failed");
            return false;
        }
    }
    true
}

async fn handle_frame(
    ws: &mut WebSocketStream<TcpStream>,
    session: &mut ClientSession,
    incoming: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>,
) -> bool {
    let msg = match incoming {
        Some(Ok(msg)) => msg,
        Some(Err(err)) => {
            tracing::debug!(error = %err, "meet demo WebSocket read failed");
            return false;
        }
        None => return false,
    };
    match msg {
        Message::Text(text) => handle_stanza(ws, session, parse_client_stanza(text.as_str())).await,
        Message::Ping(payload) => match ws.send(Message::Pong(payload)).await {
            Ok(()) => true,
            Err(err) => {
                tracing::debug!(error = %err, "meet demo WebSocket pong failed");
                false
            }
        },
        Message::Close(_) => false,
        Message::Binary(_) | Message::Pong(_) | Message::Frame(_) => true,
    }
}

async fn handle_stanza(
    ws: &mut WebSocketStream<TcpStream>,
    session: &mut ClientSession,
    stanza: ClientStanza,
) -> bool {
    match stanza {
        ClientStanza::StreamOpen { to } => handle_stream_open(ws, session, to).await,
        ClientStanza::StreamClose => {
            close_cleanly(ws).await;
            false
        }
        ClientStanza::SaslAuth => {
            session.authenticated = true;
            send_stanzas(ws, [build_sasl_success()]).await
        }
        ClientStanza::BindIq { id } => {
            let jid = format!(
                "anon-{}@{}/res-{}",
                session.client_id, session.domain, session.client_id
            );
            send_stanzas(ws, [build_bind_result(&id, &jid)]).await
        }
        ClientStanza::ExtDiscoIq { id, to } => {
            send_stanzas(ws, [build_extdisco_result(&to, &id)]).await
        }
        ClientStanza::ConferenceIq { id, to, room } => {
            send_stanzas(ws, [build_conference_result(&to, &id, &room)]).await
        }
        ClientStanza::PingIq { id, to } => send_stanzas(ws, [build_iq_result(&to, &id)]).await,
        ClientStanza::Presence(presence) => handle_presence(ws, session, &presence).await,
        ClientStanza::GroupChat { to, body } => {
            handle_groupchat(session, &to, &body);
            true
        }
        ClientStanza::Unknown => true,
    }
}

async fn handle_stream_open(
    ws: &mut WebSocketStream<TcpStream>,
    session: &mut ClientSession,
    to: String,
) -> bool {
    session.domain = to;
    let stream_id = format!("demo-stream-{}", session.client_id);
    let open = build_stream_open(&session.domain, &stream_id);
    let features = build_stream_features(session.authenticated);
    send_stanzas(ws, [open, features]).await
}

async fn handle_presence(
    ws: &mut WebSocketStream<TcpStream>,
    session: &mut ClientSession,
    presence: &ClientPresence,
) -> bool {
    let Some((room_jid, endpoint_id)) = presence.to.rsplit_once('/') else {
        return true;
    };
    if room_jid.is_empty() || endpoint_id.is_empty() {
        return true;
    }
    if presence.presence_type.as_deref() == Some("unavailable") {
        session.leave_if_joined();
        return true;
    }
    if session
        .joined
        .as_ref()
        .is_some_and(|(joined_room, joined_ep)| joined_room != room_jid || joined_ep != endpoint_id)
    {
        session.leave_if_joined();
    }
    let target = ClientTarget {
        room_jid,
        endpoint_id,
        client_id: session.client_id,
    };
    session.joined = Some((room_jid.to_owned(), endpoint_id.to_owned()));
    let replies = session
        .broker
        .upsert_presence(&target, &session.outbound_tx, presence);
    send_stanzas(ws, replies).await
}

fn handle_groupchat(session: &ClientSession, to: &str, body: &str) {
    let Some((joined_room, endpoint_id)) = session.joined.as_ref() else {
        return;
    };
    let room_jid = if to.is_empty() {
        joined_room.as_str()
    } else {
        to
    };
    session.broker.broadcast_chat(room_jid, endpoint_id, body);
}
