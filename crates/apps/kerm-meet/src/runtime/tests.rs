//! Loopback runtime tests for `kerm-meet` graceful session disconnect.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use kerm_meet_rt::{
    ConnectionState, DisplayName, EndpointId, MeetEvent, MeetSessionConfig, RoomName,
};
use tokio::{net::TcpListener, sync::mpsc, task::JoinHandle, time::timeout};
use tokio_tungstenite::{accept_hdr_async, tungstenite::Message};

use super::{Action, RuntimeContext, dispatch_effects, spawn_session_handle};
use crate::{
    action::Effect,
    config::{ConfigStore, MeetConfig},
};

const HANDSHAKE_REPLIES: &[&[&str]] = &[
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
    &[],
];

fn spawn_disconnect_probe_server(listener: TcpListener) -> JoinHandle<bool> {
    tokio::spawn(async move {
        let Ok((stream, _)) = listener.accept().await else {
            return false;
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
            return false;
        };

        for replies in HANDSHAKE_REPLIES {
            if ws.next().await.is_none() {
                return false;
            }
            for reply in *replies {
                if ws.send(Message::Text((*reply).into())).await.is_err() {
                    return false;
                }
            }
        }

        while let Some(Ok(Message::Text(txt))) = ws.next().await {
            if txt.contains("<presence") && txt.contains("type=\"unavailable\"") {
                return true;
            }
        }
        false
    })
}

#[tokio::test]
async fn disconnect_session_effect_sends_unavailable_presence_before_exiting()
-> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let server = spawn_disconnect_probe_server(listener);

    let mut cfg =
        MeetSessionConfig::production(RoomName::parse("demo")?, DisplayName::parse("Me")?);
    cfg.ws_base = format!("ws://{addr}/xmpp-websocket");
    cfg.xmpp_domain = "test.local".to_owned();
    cfg.muc_domain = "muc.test.local".to_owned();
    cfg.focus_jid = "focus.test.local".to_owned();
    cfg.endpoint_id = EndpointId::parse("kerm1234")?;

    let (tx, mut rx) = mpsc::channel(32);
    let handle = spawn_session_handle(cfg, 1, tx.clone());
    let mut ctx = RuntimeContext {
        store: ConfigStore::new(),
        config: MeetConfig::default(),
        tx,
        active_session: Some(handle),
        active_voice: None,
    };

    timeout(Duration::from_secs(3), async {
        while let Some(action) = rx.recv().await {
            if matches!(
                action,
                Action::Meet {
                    event: MeetEvent::ConnectionChanged(ConnectionState::Connected),
                    ..
                }
            ) {
                break;
            }
        }
    })
    .await?;

    dispatch_effects(&mut ctx, vec![Effect::DisconnectSession]).await;
    assert!(ctx.active_session.is_none());

    let saw_unavailable = timeout(Duration::from_secs(2), server).await??;
    assert!(saw_unavailable);
    Ok(())
}
