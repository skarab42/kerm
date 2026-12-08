//! Deterministic loopback WebSocket tests for `kerm-meet-rt` handshake, presence, and chat.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use kerm_meet_rt::{
    ConnectionState, DisplayName, EndpointId, MeetCommand, MeetEvent, MeetSessionConfig, RoomName,
    run_session,
};
use tokio::{net::TcpListener, sync::mpsc, task::JoinHandle, time::timeout};
use tokio_tungstenite::{accept_hdr_async, tungstenite::Message};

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
