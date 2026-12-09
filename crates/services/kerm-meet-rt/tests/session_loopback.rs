//! Deterministic loopback WebSocket tests for `kerm-meet-rt` handshake, presence, and chat.
#![expect(
    clippy::let_underscore_must_use,
    reason = "loopback XMPP test servers ignore expected peer disconnects during teardown"
)]

use std::{sync::Once, time::Duration};

use futures_util::{SinkExt, StreamExt};
use kerm_meet_rt::{
    ConnectionState, DisplayName, EndpointId, MeetCommand, MeetEvent, MeetSessionConfig, RoomName,
    run_session,
};
use tokio::{net::TcpListener, sync::mpsc, task::JoinHandle, time::timeout};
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
    ("extdisco:2", &[]),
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
            "<iq from='demo@muc.test.local/focus' id='disco_1' type='get' xmlns='jabber:client'><query xmlns='http://jabber.org/protocol/disco#info'/></iq>",
            "<iq from='test.local' id='ping_1' type='get' xmlns='jabber:client'><ping xmlns='urn:xmpp:ping'/></iq>",
            "<presence from='demo@muc.test.local/peer1' xmlns='jabber:client'><nick xmlns='http://jabber.org/protocol/nick'>Alice</nick><audiomuted>false</audiomuted><videomuted>false</videomuted><jitsi_participant_raisedHand>1</jitsi_participant_raisedHand></presence>",
            "<presence from='demo@muc.test.local/peer1' xmlns='jabber:client'><nick xmlns='http://jabber.org/protocol/nick'>Alice</nick><audiomuted>false</audiomuted><videomuted>false</videomuted></presence>",
        ],
    ),
];

fn spawn_mock_xmpp_server(listener: TcpListener) -> JoinHandle<Result<(), String>> {
    tokio::spawn(async move {
        let mut ws = accept_mock_ws(listener).await?;
        for (expected, replies) in HANDSHAKE_EXCHANGES {
            let Some(Ok(Message::Text(txt))) = ws.next().await else {
                return Err(format!("missing client stanza for {expected}"));
            };
            if !txt.contains(expected) {
                return Err(format!("expected {expected}, got: {txt}"));
            }
            for reply in *replies {
                ws.send(Message::Text((*reply).into()))
                    .await
                    .map_err(|e| format!("send reply failed: {e}"))?;
            }
        }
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
        for (expected, replies) in HANDSHAKE_EXCHANGES {
            let Some(Ok(Message::Text(txt))) = ws.next().await else {
                return Err(format!("missing client stanza for {expected}"));
            };
            if !txt.contains(expected) {
                return Err(format!("expected {expected}, got: {txt}"));
            }
            for reply in *replies {
                ws.send(Message::Text((*reply).into()))
                    .await
                    .map_err(|e| format!("send reply failed: {e}"))?;
            }
        }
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
        for (expected, replies) in HANDSHAKE_EXCHANGES {
            let Some(Ok(Message::Text(txt))) = ws.next().await else {
                return Err(format!("missing client stanza for {expected}"));
            };
            if !txt.contains(expected) {
                return Err(format!("expected {expected}, got: {txt}"));
            }
            for reply in *replies {
                ws.send(Message::Text((*reply).into()))
                    .await
                    .map_err(|e| format!("send reply failed: {e}"))?;
            }
        }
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
