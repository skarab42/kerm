//! Deterministic loopback WebSocket tests for `kerm-meet-rt` handshake, presence, and chat.
#![expect(
    clippy::let_underscore_must_use,
    reason = "loopback XMPP test servers ignore expected peer disconnects during teardown"
)]

use std::{net::SocketAddr, sync::Once, time::Duration};

use futures_util::{SinkExt, StreamExt};
use kerm_meet_rt::{
    ConnectionState, DisplayName, EndpointId, MeetCommand, MeetEvent, MeetRtError,
    MeetSessionConfig, RoomJoinFailure, RoomName, run_session, xml::build_stream_close,
};
use tokio::{
    net::TcpListener,
    sync::{mpsc, oneshot},
    task::JoinHandle,
    time::timeout,
};
use tokio_tungstenite::{accept_hdr_async, tungstenite::Message};
use tracing_subscriber::EnvFilter;

static INIT_TRACING: Once = Once::new();

fn init_test_tracing() {
    INIT_TRACING.call_once(|| {
        if tracing_subscriber::fmt()
            .with_test_writer()
            .with_env_filter(EnvFilter::from_default_env())
            .try_init()
            .is_err()
        {
            // Global subscriber already installed by another test in this binary.
        }
    });
}

const HANDSHAKE_EXCHANGES: &[(&str, &[&str])] = &[
    (
        "<open",
        &[
            "<open from='test.local' xmlns='urn:ietf:params:xml:ns:xmpp-framing'/>",
            "<stream:features xmlns:stream='http://etherx.jabber.org/streams'><mechanisms xmlns='urn:ietf:params:xml:ns:xmpp-sasl'><mechanism>ANONYMOUS</mechanism></mechanisms></stream:features>",
        ],
    ),
    (
        "<auth",
        &["<success xmlns='urn:ietf:params:xml:ns:xmpp-sasl'/>"],
    ),
    (
        "<open",
        &[
            "<open from='test.local' xmlns='urn:ietf:params:xml:ns:xmpp-framing'/>",
            "<stream:features xmlns:stream='http://etherx.jabber.org/streams'><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'><required/></bind></stream:features>",
        ],
    ),
    (
        "<bind",
        &[
            "<iq type='result' id='bind_1' xmlns='jabber:client'><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'><jid>u1@test.local/res</jid></bind></iq>",
        ],
    ),
    ("extdisco:2", &[EXTDISCO_EMPTY]),
    (
        "<conference",
        &[
            "<iq type='result' id='conf_1' xmlns='jabber:client'><conference ready='true' xmlns='http://jitsi.org/protocol/focus'/></iq>",
        ],
    ),
    (
        "<presence",
        &[
            "<presence from='demo@muc.test.local/peer1' xmlns='jabber:client'><nick xmlns='http://jabber.org/protocol/nick'>Alice</nick><audiomuted>false</audiomuted><videomuted>false</videomuted></presence>",
            SELF_PRESENCE,
            "<iq from='demo@muc.test.local/focus' id='disco_1' type='get' xmlns='jabber:client'><query xmlns='http://jabber.org/protocol/disco#info'/></iq>",
            "<iq from='test.local' id='ping_1' type='get' xmlns='jabber:client'><ping xmlns='urn:xmpp:ping'/></iq>",
            "<presence from='demo@muc.test.local/peer1' xmlns='jabber:client'><nick xmlns='http://jabber.org/protocol/nick'>Alice</nick><audiomuted>false</audiomuted><videomuted>false</videomuted><jitsi_participant_raisedHand>1</jitsi_participant_raisedHand></presence>",
            "<presence from='demo@muc.test.local/peer1' xmlns='jabber:client'><nick xmlns='http://jabber.org/protocol/nick'>Alice</nick><audiomuted>false</audiomuted><videomuted>false</videomuted></presence>",
        ],
    ),
];

async fn replay_mock_handshake(
    ws: &mut tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
    exchanges: &[(&str, &[&str])],
) -> Result<(), String> {
    for (expected, replies) in exchanges {
        let Some(Ok(Message::Text(txt))) = ws.next().await else {
            return Err(format!("missing client stanza for {expected}"));
        };
        if !txt.contains(expected) {
            return Err(format!("expected {expected}, got: {txt}"));
        }
        for reply in *replies {
            ws.send(Message::Text((*reply).into()))
                .await
                .map_err(|err| format!("send reply failed: {err}"))?;
        }
    }
    Ok(())
}

fn spawn_mock_xmpp_server(listener: TcpListener) -> JoinHandle<Result<(), String>> {
    tokio::spawn(async move {
        let mut ws = accept_mock_ws(listener).await?;
        replay_mock_handshake(&mut ws, HANDSHAKE_EXCHANGES).await?;
        pump_mock_server(&mut ws).await
    })
}

async fn accept_mock_ws(
    listener: TcpListener,
) -> Result<tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>, String> {
    let (stream, _) = listener
        .accept()
        .await
        .map_err(|e| format!("accept failed: {e}"))?;
    accept_hdr_async(
        stream,
        |_req: &tokio_tungstenite::tungstenite::handshake::server::Request,
         mut resp: tokio_tungstenite::tungstenite::handshake::server::Response| {
            resp.headers_mut().insert(
                "Sec-WebSocket-Protocol",
                tokio_tungstenite::tungstenite::http::HeaderValue::from_static("xmpp"),
            );
            Ok(resp)
        },
    )
    .await
    .map_err(|e| format!("ws accept failed: {e}"))
}

async fn pump_mock_server(
    ws: &mut tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
) -> Result<(), String> {
    let (mut saw_disco_reply, mut saw_ping_reply, mut saw_leave) = (false, false, false);
    while let Some(Ok(Message::Text(txt))) = ws.next().await {
        if txt.contains("id=\"disco_1\"")
            && txt.contains("type=\"result\"")
            && txt.contains("urn:xmpp:jingle:1")
        {
            saw_disco_reply = true;
        }
        if txt.contains("id=\"ping_1\"") && txt.contains("type=\"result\"") {
            saw_ping_reply = true;
        }
        if txt.contains("<body>hello from kerm</body>") {
            ws.send(Message::Text(
                "<message from='demo@muc.test.local/kerm1234' type='groupchat' xmlns='jabber:client'><body>hello from kerm</body></message>".into(),
            ))
            .await
            .map_err(|e| format!("echo chat failed: {e}"))?;
        }
        if txt.contains("type=\"unavailable\"") {
            saw_leave = true;
            break;
        }
    }

    if !(saw_disco_reply && saw_ping_reply && saw_leave) {
        return Err(format!(
            "missing replies: disco={saw_disco_reply} ping={saw_ping_reply} leave={saw_leave}"
        ));
    }
    Ok(())
}

#[tokio::test]
async fn completes_xmpp_handshake_tracks_participants_and_relays_chat()
-> Result<(), Box<dyn std::error::Error>> {
    init_test_tracing();
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let server = spawn_mock_xmpp_server(listener);

    let mut cfg =
        MeetSessionConfig::production(RoomName::parse("demo")?, DisplayName::parse("Me")?);
    cfg.ws_base = format!("ws://{addr}/xmpp-websocket");
    cfg.xmpp_domain = "test.local".to_owned();
    cfg.muc_domain = "muc.test.local".to_owned();
    cfg.focus_jid = "focus.test.local".to_owned();
    cfg.endpoint_id = EndpointId::parse("kerm1234")?;

    let (ev_tx, mut ev_rx) = mpsc::channel(32);
    let (cmd_tx, cmd_rx) = mpsc::channel(16);
    let client = tokio::spawn(run_session(cfg, ev_tx, cmd_rx));

    let (mut saw_connected, mut saw_hand_raised, mut saw_hand_lowered, mut saw_chat) =
        (false, false, false, false);
    while !(saw_connected && saw_hand_raised && saw_hand_lowered && saw_chat) {
        match timeout(Duration::from_secs(3), ev_rx.recv()).await? {
            Some(MeetEvent::ConnectionChanged(ConnectionState::Connected)) => {
                saw_connected = true;
                cmd_tx
                    .send(MeetCommand::SendChat("hello from kerm".to_owned()))
                    .await?;
            }
            Some(MeetEvent::ParticipantUpserted(p)) if p.nick == "Alice" => {
                assert!(!p.media.audio_muted && !p.media.video_muted);
                if p.media.raised_hand {
                    saw_hand_raised = true;
                } else if saw_hand_raised {
                    saw_hand_lowered = true;
                }
            }
            Some(MeetEvent::MessageReceived(msg)) if msg.body == "hello from kerm" => {
                assert!(msg.is_self);
                saw_chat = true;
            }
            Some(_) => {}
            None => break,
        }
    }

    assert!(saw_connected && saw_hand_raised && saw_hand_lowered && saw_chat);
    cmd_tx.send(MeetCommand::Disconnect).await?;
    let _ = timeout(Duration::from_secs(2), client).await?;
    let server_result = timeout(Duration::from_secs(2), server).await??;
    assert_eq!(server_result, Ok(()));
    Ok(())
}

const SELF_PRESENCE: &str = "<presence from='demo@muc.test.local/kerm1234' xmlns='jabber:client'><x xmlns='http://jabber.org/protocol/muc#user'><status code='110'/></x></presence>";
const REJECT_JOIN: &str = "<presence from='demo@muc.test.local/kerm1234' type='error' xmlns='jabber:client'><error type='cancel'><not-authorized xmlns='urn:ietf:params:xml:ns:xmpp-stanzas'/></error></presence>";
const PEER_PRESENCE: &str = "<presence from='demo@muc.test.local/peer1' xmlns='jabber:client'><nick xmlns='http://jabber.org/protocol/nick'>Alice</nick></presence>";

fn spawn_gated_room(
    listener: TcpListener,
    reply: oneshot::Receiver<Option<&'static str>>,
) -> JoinHandle<Result<(), String>> {
    tokio::spawn(async move {
        let mut ws = accept_mock_ws(listener).await?;
        replay_until_admission(&mut ws).await?;
        if let Some(stanza) = reply.await.map_err(|err| err.to_string())? {
            ws.send(Message::Text(stanza.into()))
                .await
                .map_err(|err| err.to_string())?;
        }
        while let Some(Ok(frame)) = ws.next().await {
            if frame.is_close() {
                break;
            }
        }
        Ok(())
    })
}

async fn wait_for_peer_without_join(ev_rx: &mut mpsc::Receiver<MeetEvent>) -> Result<(), String> {
    while let Some(event) = ev_rx.recv().await {
        match event {
            MeetEvent::ConnectionChanged(ConnectionState::Connected)
            | MeetEvent::JoinedRoom { .. } => {
                return Err("announced room entry before self-presence".to_owned());
            }
            MeetEvent::ParticipantUpserted(participant) if participant.endpoint_id == "peer1" => {
                return Ok(());
            }
            MeetEvent::Error(err) => return Err(err),
            _ => {}
        }
    }
    Err("session closed before reporting existing occupant".to_owned())
}

async fn replay_until_admission(
    ws: &mut tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
) -> Result<(), String> {
    let Some((_, before_join)) = HANDSHAKE_EXCHANGES.split_last() else {
        return Err("missing handshake fixture".to_owned());
    };
    replay_mock_handshake(ws, before_join).await?;
    replay_mock_handshake(ws, &[("<presence", &[PEER_PRESENCE])]).await
}

fn admission_config(
    addr: SocketAddr,
    handshake_timeout: Duration,
) -> Result<MeetSessionConfig, MeetRtError> {
    Ok(MeetSessionConfig {
        ws_base: format!("ws://{addr}/xmpp-websocket"),
        xmpp_domain: "test.local".to_owned(),
        muc_domain: "muc.test.local".to_owned(),
        focus_jid: "focus.test.local".to_owned(),
        endpoint_id: EndpointId::parse("kerm1234")?,
        handshake_timeout,
        ..MeetSessionConfig::production(RoomName::parse("demo")?, DisplayName::parse("Me")?)
    })
}

async fn assert_close_stanzas(
    ws: &mut tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
    expect_muc_leave: bool,
) -> Result<(), String> {
    let mut left_room = false;
    while let Some(Ok(frame)) = ws.next().await {
        match frame {
            Message::Text(text) if text == build_stream_close() => {
                assert_eq!(left_room, expect_muc_leave);
                return Ok(());
            }
            Message::Text(text) if text.contains(r#"type="unavailable""#) => {
                assert!(text.contains(r#"to="demo@muc.test.local/kerm1234""#));
                left_room = true;
            }
            Message::Text(text) if expect_muc_leave && text.starts_with("<presence ") => {
                return Err("sent a room presence update before admission".to_owned());
            }
            Message::Close(_) => break,
            _ => {}
        }
    }
    Err("missing XMPP close frame from client".to_owned())
}

async fn assert_clean_disconnect(
    ev_rx: &mut mpsc::Receiver<MeetEvent>,
    expected_join: bool,
) -> Result<(), String> {
    let mut joined = false;
    while let Some(event) = ev_rx.recv().await {
        match event {
            MeetEvent::ConnectionChanged(ConnectionState::Connected) => {
                assert!(expected_join, "connection opened before cancellation");
            }
            MeetEvent::JoinedRoom { .. } => joined = true,
            MeetEvent::ConnectionChanged(ConnectionState::Disconnected) => {
                assert_eq!(joined, expected_join);
                return Ok(());
            }
            MeetEvent::Error(err) => return Err(err),
            MeetEvent::RoomJoinFailed(err) => return Err(err.to_string()),
            _ => {}
        }
    }
    Err("missing disconnected event".to_owned())
}

#[tokio::test]
async fn server_framed_close_ends_session_while_websocket_remains_open()
-> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let cfg = admission_config(listener.local_addr()?, Duration::from_secs(5))?;
    let (release, hold_open) = oneshot::channel();
    let server = tokio::spawn(async move {
        let mut ws = accept_mock_ws(listener).await?;
        replay_mock_handshake(&mut ws, HANDSHAKE_EXCHANGES).await?;
        ws.send(Message::Text(
            "<f:close xmlns:f='urn:ietf:params:xml:ns:xmpp-framing'/>".into(),
        ))
        .await
        .map_err(|err| err.to_string())?;
        assert_close_stanzas(&mut ws, false).await?;
        hold_open.await.map_err(|err| err.to_string())
    });

    let (events, mut ev_rx) = mpsc::channel(16);
    let (_cmd_tx, cmds) = mpsc::channel(4);
    let client = tokio::spawn(run_session(cfg, events, cmds));

    timeout(
        Duration::from_secs(2),
        assert_clean_disconnect(&mut ev_rx, true),
    )
    .await??;
    release
        .send(())
        .map_err(|()| "server did not hold socket open")?;
    timeout(Duration::from_secs(2), server).await???;
    timeout(Duration::from_secs(2), client).await??;
    Ok(())
}

#[tokio::test]
async fn disconnect_during_pending_room_entry_leaves_and_closes_without_joining()
-> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let cfg = admission_config(listener.local_addr()?, Duration::from_secs(5))?;
    let server = tokio::spawn(async move {
        let mut ws = accept_mock_ws(listener).await?;
        replay_until_admission(&mut ws).await?;
        assert_close_stanzas(&mut ws, true).await
    });
    let (events, mut ev_rx) = mpsc::channel(16);
    let (cmd_tx, cmds) = mpsc::channel(4);
    let client = tokio::spawn(run_session(cfg, events, cmds));

    timeout(
        Duration::from_secs(2),
        wait_for_peer_without_join(&mut ev_rx),
    )
    .await??;
    cmd_tx.send(MeetCommand::SetAudioMuted(false)).await?;
    cmd_tx.send(MeetCommand::Disconnect).await?;
    timeout(
        Duration::from_secs(2),
        assert_clean_disconnect(&mut ev_rx, false),
    )
    .await??;
    timeout(Duration::from_secs(2), server).await???;
    timeout(Duration::from_secs(2), client).await??;
    Ok(())
}

#[tokio::test]
async fn room_entry_advertises_latest_media_preferences_after_many_updates()
-> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let cfg = admission_config(listener.local_addr()?, Duration::from_secs(5))?;
    let (admit, admission) = oneshot::channel();
    let server = tokio::spawn(async move {
        let mut ws = accept_mock_ws(listener).await?;
        replay_until_admission(&mut ws).await?;
        admission.await.map_err(|err| err.to_string())?;
        ws.send(Message::Text(SELF_PRESENCE.into()))
            .await
            .map_err(|err| err.to_string())?;
        while let Some(Ok(Message::Text(text))) = ws.next().await {
            if text.contains("<audiomuted>false</audiomuted>")
                && text.contains("<videomuted>false</videomuted>")
                && text.contains("<jitsi_participant_raisedHand>1</jitsi_participant_raisedHand>")
            {
                return Ok(());
            }
        }
        Err("missing the latest media preferences after room admission".to_owned())
    });

    let (events, mut ev_rx) = mpsc::channel(16);
    let (cmd_tx, cmds) = mpsc::channel(4);
    let client = tokio::spawn(run_session(cfg, events, cmds));
    timeout(Duration::from_secs(2), async {
        wait_for_peer_without_join(&mut ev_rx).await?;
        for _ in 0..10 {
            cmd_tx
                .send(MeetCommand::SetAudioMuted(true))
                .await
                .map_err(|err| err.to_string())?;
        }
        for command in [
            MeetCommand::SetAudioMuted(false),
            MeetCommand::SetVideoMuted(false),
            MeetCommand::SetRaisedHand(true),
        ] {
            cmd_tx.send(command).await.map_err(|err| err.to_string())?;
        }
        admit
            .send(())
            .map_err(|()| "server closed before admission".to_owned())
    })
    .await??;
    timeout(Duration::from_secs(2), server).await???;
    drop(cmd_tx);
    timeout(Duration::from_secs(2), client).await??;
    Ok(())
}

async fn verify_room_admission(
    reply: Option<&'static str>,
    expected_error: Option<RoomJoinFailure>,
) -> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let (reply_tx, reply_rx) = oneshot::channel();
    let server = spawn_gated_room(listener, reply_rx);
    let cfg = admission_config(addr, Duration::from_millis(500))?;
    let (ev_tx, mut ev_rx) = mpsc::channel(16);
    let (cmd_tx, cmd_rx) = mpsc::channel(4);
    let client = tokio::spawn(run_session(cfg, ev_tx, cmd_rx));

    timeout(
        Duration::from_secs(2),
        wait_for_peer_without_join(&mut ev_rx),
    )
    .await??;
    reply_tx
        .send(reply)
        .map_err(|_| "fixture closed before reply")?;
    timeout(
        Duration::from_secs(2),
        assert_admission_result(&mut ev_rx, expected_error),
    )
    .await??;

    if expected_error.is_none() {
        cmd_tx.send(MeetCommand::Disconnect).await?;
    }
    timeout(Duration::from_secs(2), client).await??;
    timeout(Duration::from_secs(2), server).await???;
    Ok(())
}

async fn assert_admission_result(
    ev_rx: &mut mpsc::Receiver<MeetEvent>,
    expected_error: Option<RoomJoinFailure>,
) -> Result<(), String> {
    let mut connected = false;
    let mut saw_error = false;
    while let Some(event) = ev_rx.recv().await {
        match event {
            MeetEvent::ConnectionChanged(ConnectionState::Connected) => {
                assert!(expected_error.is_none(), "joined a rejected or silent room");
                connected = true;
            }
            MeetEvent::JoinedRoom {
                room,
                local_endpoint_id,
            } => {
                assert!(expected_error.is_none() && connected);
                assert_eq!(room, "demo");
                assert_eq!(local_endpoint_id, "kerm1234");
                return Ok(());
            }
            MeetEvent::RoomJoinFailed(failure) => {
                assert_eq!(Some(failure), expected_error);
                saw_error = true;
            }
            MeetEvent::Error(err) => return Err(err),
            MeetEvent::ConnectionChanged(ConnectionState::Disconnected) if saw_error => {
                return Ok(());
            }
            _ => {}
        }
    }
    Err("room did not report the expected admission result".to_owned())
}

#[tokio::test]
async fn room_entry_waits_for_own_presence() -> Result<(), Box<dyn std::error::Error>> {
    verify_room_admission(Some(SELF_PRESENCE), None).await
}

#[tokio::test]
async fn room_entry_reports_rejected_presence() -> Result<(), Box<dyn std::error::Error>> {
    verify_room_admission(Some(REJECT_JOIN), Some(RoomJoinFailure::Rejected)).await
}

#[tokio::test]
async fn room_entry_times_out_without_own_presence() -> Result<(), Box<dyn std::error::Error>> {
    verify_room_admission(None, Some(RoomJoinFailure::TimedOut)).await
}

#[tokio::test]
async fn connect_async_times_out_on_silent_tcp_listener() -> Result<(), Box<dyn std::error::Error>>
{
    init_test_tracing();
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let _silent_server = tokio::spawn(async move {
        if let Ok((_stream, _)) = listener.accept().await {
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });

    let mut cfg =
        MeetSessionConfig::production(RoomName::parse("demo")?, DisplayName::parse("Me")?);
    cfg.ws_base = format!("ws://{addr}/xmpp-websocket");
    cfg.handshake_timeout = Duration::from_millis(100);

    let (ev_tx, mut ev_rx) = mpsc::channel(16);
    let (_cmd_tx, cmd_rx) = mpsc::channel(4);
    let client = tokio::spawn(run_session(cfg, ev_tx, cmd_rx));

    let mut saw_error = false;
    timeout(Duration::from_secs(1), async {
        while let Some(ev) = ev_rx.recv().await {
            if let MeetEvent::Error(msg) = ev {
                assert!(msg.contains("timed out"), "unexpected error: {msg}");
                saw_error = true;
                break;
            }
        }
    })
    .await?;

    assert!(saw_error);
    let _ = timeout(Duration::from_secs(1), client).await?;
    Ok(())
}

const JINGLE_AUTH_STANZAS: &[&str] = &[
    // Non-focus session-initiate & session-terminate must be ignored (no ack, no event).
    "<iq from='demo@muc.test.local/evilpeer' id='evil_init' type='set' xmlns='jabber:client'><jingle action='session-initiate' initiator='demo@muc.test.local/evilpeer' sid='evil-sid' xmlns='urn:xmpp:jingle:1'><content name='audio'><description media='audio' xmlns='urn:xmpp:jingle:apps:rtp:1'><payload-type id='111' name='opus' clockrate='48000'/></description><transport ufrag='u1' pwd='p1' xmlns='urn:xmpp:jingle:transports:ice-udp:1'/></content></jingle></iq>",
    "<iq from='demo@muc.test.local/evilpeer' id='evil_term' type='set' xmlns='jabber:client'><jingle action='session-terminate' sid='evil-sid' xmlns='urn:xmpp:jingle:1'/></iq>",
    // Valid focus session-initiate establishes active sid = 'real-sid'.
    "<iq from='demo@muc.test.local/focus' id='focus_init' type='set' xmlns='jabber:client'><jingle action='session-initiate' initiator='demo@muc.test.local/focus' sid='real-sid' xmlns='urn:xmpp:jingle:1'><content name='audio'><description media='audio' xmlns='urn:xmpp:jingle:apps:rtp:1'><payload-type id='111' name='opus' clockrate='48000'/></description><transport ufrag='u2' pwd='p2' xmlns='urn:xmpp:jingle:transports:ice-udp:1'/></content></jingle></iq>",
    // Wrong-sid source-add from focus must be ignored.
    "<iq from='demo@muc.test.local/focus' id='wrong_sa' type='set' xmlns='jabber:client'><jingle action='source-add' sid='other-sid' xmlns='urn:xmpp:jingle:1'><content name='audio'><description media='audio' xmlns='urn:xmpp:jingle:apps:rtp:1'><source ssrc='111' xmlns='urn:xmpp:jingle:apps:rtp:ssma:0'/></description></content></jingle></iq>",
    // Spoofed terminate from non-focus with real sid must be ignored.
    "<iq from='demo@muc.test.local/evilpeer' id='evil_term_real' type='set' xmlns='jabber:client'><jingle action='session-terminate' sid='real-sid' xmlns='urn:xmpp:jingle:1'/></iq>",
    // Wrong-sid terminate from focus must be ignored.
    "<iq from='demo@muc.test.local/focus' id='focus_term_wrong' type='set' xmlns='jabber:client'><jingle action='session-terminate' sid='wrong-sid' xmlns='urn:xmpp:jingle:1'/></iq>",
    // Valid focus source-add & session-terminate with matching sid must be accepted.
    "<iq from='demo@muc.test.local/focus' id='focus_sa' type='set' xmlns='jabber:client'><jingle action='source-add' sid='real-sid' xmlns='urn:xmpp:jingle:1'><content name='audio'><description media='audio' xmlns='urn:xmpp:jingle:apps:rtp:1'><source ssrc='222' xmlns='urn:xmpp:jingle:apps:rtp:ssma:0'/></description></content></jingle></iq>",
    "<iq from='demo@muc.test.local/focus' id='focus_term' type='set' xmlns='jabber:client'><jingle action='session-terminate' sid='real-sid' xmlns='urn:xmpp:jingle:1'/></iq>",
];

fn spawn_jingle_auth_server(listener: TcpListener) -> JoinHandle<Result<Vec<String>, String>> {
    tokio::spawn(async move {
        let mut ws = accept_mock_ws(listener).await?;
        replay_mock_handshake(&mut ws, HANDSHAKE_EXCHANGES).await?;
        for stanza in JINGLE_AUTH_STANZAS {
            ws.send(Message::Text((*stanza).into()))
                .await
                .map_err(|e| format!("send jingle stanza failed: {e}"))?;
        }
        let mut received = Vec::new();
        while let Some(Ok(Message::Text(txt))) = ws.next().await {
            let s = txt.to_string();
            let is_leave = s.contains("type=\"unavailable\"");
            received.push(s);
            if is_leave {
                break;
            }
        }
        Ok(received)
    })
}

#[tokio::test]
async fn rejects_unauthenticated_and_mismatched_sid_jingle_iqs()
-> Result<(), Box<dyn std::error::Error>> {
    init_test_tracing();
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let server = spawn_jingle_auth_server(listener);

    let mut cfg =
        MeetSessionConfig::production(RoomName::parse("demo")?, DisplayName::parse("Me")?);
    cfg.ws_base = format!("ws://{addr}/xmpp-websocket");
    cfg.xmpp_domain = "test.local".to_owned();
    cfg.muc_domain = "muc.test.local".to_owned();
    cfg.focus_jid = "focus.test.local".to_owned();
    cfg.endpoint_id = EndpointId::parse("kerm1234")?;

    let (ev_tx, mut ev_rx) = mpsc::channel(32);
    let (cmd_tx, cmd_rx) = mpsc::channel(16);
    let client = tokio::spawn(run_session(cfg, ev_tx, cmd_rx));

    let mut jingle_events = Vec::new();
    while jingle_events.len() < 3 {
        match timeout(Duration::from_secs(3), ev_rx.recv()).await? {
            Some(MeetEvent::JingleOfferReceived(o)) => {
                jingle_events.push(format!("offer:{}", o.sid));
            }
            Some(MeetEvent::JingleSourcesAdded(u)) => jingle_events.push(format!("add:{}", u.sid)),
            Some(MeetEvent::JingleTerminated { sid }) => jingle_events.push(format!("term:{sid}")),
            Some(_) => {}
            None => break,
        }
    }

    assert_eq!(
        jingle_events,
        vec!["offer:real-sid", "add:real-sid", "term:real-sid"]
    );

    cmd_tx.send(MeetCommand::Disconnect).await?;
    let _ = timeout(Duration::from_secs(2), client).await?;
    let client_stanzas = timeout(Duration::from_secs(2), server).await???;
    assert_jingle_iq_acks(&client_stanzas);
    Ok(())
}

fn assert_jingle_iq_acks(client_stanzas: &[String]) {
    for rejected_id in [
        "evil_init",
        "evil_term",
        "wrong_sa",
        "evil_term_real",
        "focus_term_wrong",
    ] {
        assert!(
            !client_stanzas
                .iter()
                .any(|s| s.contains(&format!("id=\"{rejected_id}\""))),
            "rejected IQ {rejected_id} must not be acknowledged"
        );
    }
    for accepted_id in ["focus_init", "focus_sa", "focus_term"] {
        assert!(
            client_stanzas.iter().any(|s| {
                s.contains(&format!("id=\"{accepted_id}\"")) && s.contains("type=\"result\"")
            }),
            "accepted IQ {accepted_id} must be acknowledged"
        );
    }
}

#[tokio::test]
async fn sends_periodic_xep0199_keepalive_ping() -> Result<(), Box<dyn std::error::Error>> {
    init_test_tracing();
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;

    let server = tokio::spawn(async move {
        let mut ws = accept_mock_ws(listener).await?;
        replay_mock_handshake(&mut ws, HANDSHAKE_EXCHANGES).await?;
        while let Some(Ok(Message::Text(txt))) = ws.next().await {
            if txt.contains("urn:xmpp:ping") {
                return Ok::<String, String>(txt.to_string());
            }
        }
        Err("expected client keepalive ping IQ".to_owned())
    });

    let mut cfg =
        MeetSessionConfig::production(RoomName::parse("demo")?, DisplayName::parse("Me")?);
    cfg.ws_base = format!("ws://{addr}/xmpp-websocket");
    cfg.xmpp_domain = "kmeet.test.local".to_owned();
    cfg.muc_domain = "muc.test.local".to_owned();
    cfg.focus_jid = "focus.test.local".to_owned();
    cfg.endpoint_id = EndpointId::parse("kerm1234")?;
    cfg.keepalive_interval = Duration::from_millis(40);

    let (ev_tx, _ev_rx) = mpsc::channel(16);
    let (cmd_tx, cmd_rx) = mpsc::channel(4);
    let client = tokio::spawn(run_session(cfg, ev_tx, cmd_rx));

    let ping = timeout(Duration::from_secs(2), server).await???;
    assert!(ping.contains("urn:xmpp:ping"), "unexpected stanza: {ping}");
    assert!(ping.contains("to=\"kmeet.test.local\""));

    let _ = cmd_tx.send(MeetCommand::Disconnect).await;
    let _ = timeout(Duration::from_secs(2), client).await?;
    Ok(())
}

const EXTDISCO_EMPTY: &str = "<iq from='test.local' id='ext_1' type='result' xmlns='jabber:client'><services xmlns='urn:xmpp:extdisco:2'/></iq>";
const EXTDISCO_ERROR: &str = "<iq from='test.local' id='ext_1' type='error' xmlns='jabber:client'><error type='cancel'><service-unavailable xmlns='urn:ietf:params:xml:ns:xmpp-stanzas'/></error></iq>";
const EXTDISCO_RELAY: &str = "<iq from='test.local' id='ext_1' type='result' xmlns='jabber:client'><services xmlns='urn:xmpp:extdisco:2'><service type='turns' host='turn.test.local' port='443' transport='tcp' username='u1' password='p1'/></services></iq>";

async fn replay_before_conference(
    ws: &mut tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
) -> Result<(), String> {
    let Some((_, before_join)) = HANDSHAKE_EXCHANGES.split_last() else {
        return Err("missing handshake fixture".to_owned());
    };
    let Some((_, before_conf)) = before_join.split_last() else {
        return Err("missing conference fixture".to_owned());
    };
    let Some((_, before_extdisco)) = before_conf.split_last() else {
        return Err("missing extdisco fixture".to_owned());
    };
    replay_mock_handshake(ws, before_extdisco).await?;
    replay_mock_handshake(ws, &[("extdisco:2", &[])]).await
}

#[tokio::test]
async fn extdisco_rejection_does_not_abort_conference_allocation_or_room_entry()
-> Result<(), Box<dyn std::error::Error>> {
    init_test_tracing();
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let cfg = admission_config(listener.local_addr()?, Duration::from_secs(5))?;

    let server = tokio::spawn(async move {
        let mut ws = accept_mock_ws(listener).await?;
        replay_before_conference(&mut ws).await?;
        replay_mock_handshake(
            &mut ws,
            &[
                (
                    "<conference",
                    &[
                        EXTDISCO_ERROR,
                        "<iq type='result' id='conf_1' xmlns='jabber:client'><conference ready='true' xmlns='http://jitsi.org/protocol/focus'/></iq>",
                    ],
                ),
                ("<presence", &[SELF_PRESENCE]),
            ],
        )
        .await?;
        assert_close_stanzas(&mut ws, true).await
    });

    let (ev_tx, mut ev_rx) = mpsc::channel(16);
    let (cmd_tx, cmd_rx) = mpsc::channel(4);
    let client = tokio::spawn(run_session(cfg, ev_tx, cmd_rx));

    timeout(
        Duration::from_secs(2),
        assert_admission_result(&mut ev_rx, None),
    )
    .await??;

    cmd_tx.send(MeetCommand::Disconnect).await?;
    timeout(Duration::from_secs(2), client).await??;
    timeout(Duration::from_secs(2), server).await???;
    Ok(())
}

async fn assert_relay_before_join(ev_rx: &mut mpsc::Receiver<MeetEvent>) -> Result<(), String> {
    let mut saw_relay = false;
    while let Some(event) = ev_rx.recv().await {
        match event {
            MeetEvent::ExtDiscoServices(services) => {
                assert_eq!(services.len(), 1);
                assert_eq!(services[0].host, "turn.test.local");
                assert_eq!(services[0].port, 443);
                assert_eq!(services[0].service_type, "turns");
                saw_relay = true;
            }
            MeetEvent::ConnectionChanged(ConnectionState::Connected) => {
                assert!(saw_relay, "connected before delayed extdisco arrived");
            }
            MeetEvent::JoinedRoom { .. } => {
                assert!(saw_relay, "joined room before delayed extdisco arrived");
                return Ok(());
            }
            MeetEvent::Error(err) => return Err(err),
            MeetEvent::RoomJoinFailed(err) => return Err(err.to_string()),
            _ => {}
        }
    }
    Err("session ended before joining room".to_owned())
}

#[tokio::test]
async fn delayed_extdisco_arrives_before_room_entry_and_connected()
-> Result<(), Box<dyn std::error::Error>> {
    init_test_tracing();
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let mut cfg = admission_config(listener.local_addr()?, Duration::from_secs(5))?;
    cfg.extdisco_timeout = Duration::from_millis(500);

    let server = tokio::spawn(async move {
        let mut ws = accept_mock_ws(listener).await?;
        replay_before_conference(&mut ws).await?;
        replay_mock_handshake(
            &mut ws,
            &[(
                "<conference",
                &[
                    "<iq type='result' id='conf_1' xmlns='jabber:client'><conference ready='true' xmlns='http://jitsi.org/protocol/focus'/></iq>",
                ],
            )],
        )
        .await?;
        if let Ok(frame) = timeout(Duration::from_millis(40), ws.next()).await {
            return Err(format!(
                "client sent stanza before delayed extdisco arrived: {frame:?}"
            ));
        }
        ws.send(Message::Text(EXTDISCO_RELAY.into()))
            .await
            .map_err(|err| err.to_string())?;
        replay_mock_handshake(&mut ws, &[("<presence", &[SELF_PRESENCE])]).await?;
        assert_close_stanzas(&mut ws, true).await
    });

    let (ev_tx, mut ev_rx) = mpsc::channel(16);
    let (cmd_tx, cmd_rx) = mpsc::channel(4);
    let client = tokio::spawn(run_session(cfg, ev_tx, cmd_rx));

    timeout(Duration::from_secs(2), assert_relay_before_join(&mut ev_rx)).await??;

    cmd_tx.send(MeetCommand::Disconnect).await?;
    timeout(Duration::from_secs(2), client).await??;
    timeout(Duration::from_secs(2), server).await???;
    Ok(())
}

#[tokio::test]
async fn silent_extdisco_times_out_promptly_and_still_joins_room()
-> Result<(), Box<dyn std::error::Error>> {
    init_test_tracing();
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let mut cfg = admission_config(listener.local_addr()?, Duration::from_secs(5))?;
    cfg.extdisco_timeout = Duration::from_millis(100);

    let server = tokio::spawn(async move {
        let mut ws = accept_mock_ws(listener).await?;
        replay_before_conference(&mut ws).await?;
        replay_mock_handshake(
            &mut ws,
            &[
                (
                    "<conference",
                    &[
                        "<iq type='result' id='conf_1' xmlns='jabber:client'><conference ready='true' xmlns='http://jitsi.org/protocol/focus'/></iq>",
                    ],
                ),
                ("<presence", &[SELF_PRESENCE]),
            ],
        )
        .await?;
        assert_close_stanzas(&mut ws, true).await
    });

    let (ev_tx, mut ev_rx) = mpsc::channel(16);
    let (cmd_tx, cmd_rx) = mpsc::channel(4);
    let started = std::time::Instant::now();
    let client = tokio::spawn(run_session(cfg, ev_tx, cmd_rx));

    timeout(
        Duration::from_secs(1),
        assert_admission_result(&mut ev_rx, None),
    )
    .await??;
    assert!(
        started.elapsed() < Duration::from_millis(750),
        "silent extdisco waited too long: {:?}",
        started.elapsed()
    );

    cmd_tx.send(MeetCommand::Disconnect).await?;
    timeout(Duration::from_secs(2), client).await??;
    timeout(Duration::from_secs(2), server).await???;
    Ok(())
}

fn spawn_chat_reject_server(listener: TcpListener) -> JoinHandle<Result<(), String>> {
    tokio::spawn(async move {
        let mut ws = accept_mock_ws(listener).await?;
        replay_mock_handshake(&mut ws, HANDSHAKE_EXCHANGES).await?;
        while let Some(Ok(Message::Text(txt))) = ws.next().await {
            if txt.contains("<body>blocked chat</body>") {
                ws.send(Message::Text(
                    concat!(
                        "<message from='demo@muc.test.local' type='error' xmlns='jabber:client'>",
                        "<body>blocked chat</body>",
                        "<error type='modify'>",
                        "<not-acceptable xmlns='urn:ietf:params:xml:ns:xmpp-stanzas'/>",
                        "<text xmlns='urn:ietf:params:xml:ns:xmpp-stanzas'>messages not allowed</text>",
                        "</error></message>"
                    )
                    .into(),
                ))
                .await
                .map_err(|err| err.to_string())?;
            }
            if txt.contains("type=\"unavailable\"") {
                break;
            }
        }
        Ok(())
    })
}

#[tokio::test]
async fn rejected_groupchat_message_emits_message_send_failed()
-> Result<(), Box<dyn std::error::Error>> {
    init_test_tracing();
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let cfg = admission_config(listener.local_addr()?, Duration::from_secs(5))?;
    let server = spawn_chat_reject_server(listener);

    let (ev_tx, mut ev_rx) = mpsc::channel(32);
    let (cmd_tx, cmd_rx) = mpsc::channel(16);
    let client = tokio::spawn(run_session(cfg, ev_tx, cmd_rx));

    let mut failed_event = None;
    while failed_event.is_none() {
        match timeout(Duration::from_secs(3), ev_rx.recv()).await? {
            Some(MeetEvent::ConnectionChanged(ConnectionState::Connected)) => {
                cmd_tx
                    .send(MeetCommand::SendChat("blocked chat".to_owned()))
                    .await?;
            }
            Some(MeetEvent::MessageSendFailed { body, reason }) => {
                failed_event = Some((body, reason));
            }
            Some(_) => {}
            None => break,
        }
    }

    assert_eq!(
        failed_event,
        Some((
            Some("blocked chat".to_owned()),
            "messages not allowed".to_owned()
        ))
    );
    cmd_tx.send(MeetCommand::Disconnect).await?;
    timeout(Duration::from_secs(2), client).await??;
    timeout(Duration::from_secs(2), server).await???;
    Ok(())
}

#[tokio::test]
async fn keepalive_pong_timeout_emits_error_and_disconnects()
-> Result<(), Box<dyn std::error::Error>> {
    init_test_tracing();
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let mut cfg = admission_config(listener.local_addr()?, Duration::from_secs(5))?;
    cfg.keepalive_interval = Duration::from_millis(40);

    let (saw_ping_tx, saw_ping_rx) = oneshot::channel();
    let server = tokio::spawn(async move {
        let mut ws = accept_mock_ws(listener).await?;
        replay_mock_handshake(&mut ws, HANDSHAKE_EXCHANGES).await?;
        let mut saw_ping_tx = Some(saw_ping_tx);
        // Blackhole client keepalive pings without closing TCP.
        while let Some(Ok(frame)) = ws.next().await {
            if let Message::Text(txt) = frame
                && txt.contains("urn:xmpp:ping")
                && let Some(tx) = saw_ping_tx.take()
            {
                let _ = tx.send(());
            }
        }
        Ok::<(), String>(())
    });

    let (ev_tx, mut ev_rx) = mpsc::channel(32);
    let (_cmd_tx, cmd_rx) = mpsc::channel(4);
    let client = tokio::spawn(run_session(cfg, ev_tx, cmd_rx));

    timeout(Duration::from_secs(2), saw_ping_rx).await??;

    let mut error_msg = None;
    let mut saw_disconnected = false;
    timeout(Duration::from_secs(2), async {
        while let Some(ev) = ev_rx.recv().await {
            match ev {
                MeetEvent::Error(msg) => error_msg = Some(msg),
                MeetEvent::ConnectionChanged(ConnectionState::Disconnected) => {
                    saw_disconnected = true;
                    break;
                }
                _ => {}
            }
        }
    })
    .await?;

    let msg = error_msg.ok_or("expected MeetEvent::Error on keepalive pong timeout")?;
    assert!(
        msg.contains("ping_1") && msg.contains("timed out"),
        "unexpected error message: {msg}"
    );
    assert!(saw_disconnected, "expected Disconnected after pong timeout");

    timeout(Duration::from_secs(2), client).await??;
    timeout(Duration::from_secs(2), server).await???;
    Ok(())
}

#[tokio::test]
async fn keepalive_pong_reply_keeps_session_alive_across_multiple_ticks()
-> Result<(), Box<dyn std::error::Error>> {
    init_test_tracing();
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let mut cfg = admission_config(listener.local_addr()?, Duration::from_secs(5))?;
    cfg.keepalive_interval = Duration::from_millis(30);

    let (pongs_done_tx, pongs_done_rx) = oneshot::channel();
    let server = tokio::spawn(async move {
        let mut ws = accept_mock_ws(listener).await?;
        replay_mock_handshake(&mut ws, HANDSHAKE_EXCHANGES).await?;
        let mut pong_count = 0_u32;
        let mut done_tx = Some(pongs_done_tx);
        while let Some(Ok(Message::Text(txt))) = ws.next().await {
            if txt.contains("urn:xmpp:ping") {
                pong_count += 1;
                let reply = format!(
                    "<iq from='test.local' id='ping_{pong_count}' type='result' xmlns='jabber:client'/>"
                );
                ws.send(Message::Text(reply.into()))
                    .await
                    .map_err(|err| err.to_string())?;
                if pong_count == 2
                    && let Some(tx) = done_tx.take()
                {
                    let _ = tx.send(());
                }
            } else if txt.contains("type=\"unavailable\"") {
                break;
            }
        }
        Ok::<(), String>(())
    });

    let (ev_tx, mut ev_rx) = mpsc::channel(32);
    let (cmd_tx, cmd_rx) = mpsc::channel(4);
    let client = tokio::spawn(run_session(cfg, ev_tx, cmd_rx));

    timeout(Duration::from_secs(2), pongs_done_rx).await??;
    cmd_tx.send(MeetCommand::Disconnect).await?;
    timeout(
        Duration::from_secs(2),
        assert_clean_disconnect(&mut ev_rx, true),
    )
    .await??;
    timeout(Duration::from_secs(2), client).await??;
    timeout(Duration::from_secs(2), server).await???;
    Ok(())
}
