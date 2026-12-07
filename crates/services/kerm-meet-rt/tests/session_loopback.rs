//! Deterministic loopback WebSocket tests for `kerm-meet-rt` handshake, presence, and chat.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use kerm_meet_rt::{
    ConnectionState, DisplayName, EndpointId, MeetCommand, MeetEvent, MeetSessionConfig, RoomName,
    run_session,
};
use tokio::{net::TcpListener, sync::mpsc, task::JoinHandle, time::timeout};
use tokio_tungstenite::{accept_hdr_async, tungstenite::Message};

const HANDSHAKE_EXCHANGES: &[&[&str]] = &[
    &[
        "<open from='test.local' xmlns='urn:ietf:params:xml:ns:xmpp-framing'/>",
        "<stream:features xmlns:stream='http://etherx.jabber.org/streams'><mechanisms xmlns='urn:ietf:params:xml:ns:xmpp-sasl'><mechanism>ANONYMOUS</mechanism></mechanisms></stream:features>",
    ],
    &["<success xmlns='urn:ietf:params:xml:ns:xmpp-sasl'/>"],
    &[
        "<open from='test.local' xmlns='urn:ietf:params:xml:ns:xmpp-framing'/>",
        "<stream:features xmlns:stream='http://etherx.jabber.org/streams'><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'><required/></bind></stream:features>",
    ],
    &[
        "<iq type='result' id='bind_1' xmlns='jabber:client'><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'><jid>u1@test.local/res</jid></bind></iq>",
    ],
    &[],
    &[
        "<iq type='result' id='conf_1' xmlns='jabber:client'><conference ready='true' xmlns='http://jitsi.org/protocol/focus'/></iq>",
    ],
    &[
        "<presence from='demo@muc.test.local/peer1' xmlns='jabber:client'><nick xmlns='http://jabber.org/protocol/nick'>Alice</nick><audiomuted>false</audiomuted><videomuted>false</videomuted></presence>",
    ],
];

fn spawn_mock_xmpp_server(listener: TcpListener) -> JoinHandle<()> {
    tokio::spawn(async move {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        let Ok(mut ws) = accept_hdr_async(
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
        else {
            return;
        };

        for replies in HANDSHAKE_EXCHANGES {
            let _ = ws.next().await;
            for reply in *replies {
                let _ = ws.send(Message::Text((*reply).into())).await;
            }
        }

        while let Some(Ok(Message::Text(txt))) = ws.next().await {
            if txt.contains("<body>hello from kerm</body>") {
                let _ = ws
                    .send(Message::Text(
                        "<message from='demo@muc.test.local/kerm1234' type='groupchat' xmlns='jabber:client'><body>hello from kerm</body></message>".into(),
                    ))
                    .await;
            }
            if txt.contains("type=\"unavailable\"") {
                break;
            }
        }
    })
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

    let (mut saw_connected, mut saw_alice, mut saw_chat) = (false, false, false);
    while !(saw_connected && saw_alice && saw_chat) {
        match timeout(Duration::from_secs(3), ev_rx.recv()).await? {
            Some(MeetEvent::ConnectionChanged(ConnectionState::Connected)) => {
                saw_connected = true;
                cmd_tx
                    .send(MeetCommand::SendChat("hello from kerm".to_owned()))
                    .await?;
            }
            Some(MeetEvent::ParticipantUpserted(p)) if p.nick == "Alice" => {
                assert!(!p.media.audio_muted && !p.media.video_muted);
                saw_alice = true;
            }
            Some(MeetEvent::MessageReceived(msg)) if msg.body == "hello from kerm" => {
                assert!(msg.is_self);
                saw_chat = true;
            }
            Some(_) => {}
            None => break,
        }
    }

    assert!(saw_connected && saw_alice && saw_chat);
    cmd_tx.send(MeetCommand::Disconnect).await?;
    let _ = timeout(Duration::from_secs(2), client).await;
    let _ = timeout(Duration::from_secs(2), server).await;
    Ok(())
}
