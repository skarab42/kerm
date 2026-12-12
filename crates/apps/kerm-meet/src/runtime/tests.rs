//! Loopback runtime tests for `kerm-meet` room admission and presence lifecycle.

use std::{net::SocketAddr, time::Duration};

use futures_util::{SinkExt, StreamExt};
use kerm_meet_media::{VoiceCommand, VoiceEvent, VoiceState};
use kerm_meet_rt::{
    ConnectionState, DisplayName, EndpointId, MeetCommand, MeetEvent, MeetRtError,
    MeetSessionConfig, RoomName,
};
use kerm_tui::ThemePreset;
use tokio::{
    net::TcpListener,
    sync::{mpsc, oneshot},
    task::JoinHandle,
    time::timeout,
};
use tokio_tungstenite::{accept_hdr_async, tungstenite::Message};

use super::{
    Action, RuntimeContext, dispatch_effects, handles::VoiceHandle, init_runtime_session,
    spawn_session_handle,
};
use crate::{
    action::{Effect, reduce},
    config::{ConfigStore, MeetConfig},
    i18n::TestLocaleGuard,
    state::AppState,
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
    &[
        "<iq from='test.local' id='ext_1' type='result' xmlns='jabber:client'><services xmlns='urn:xmpp:extdisco:2'/></iq>",
    ],
    &[
        "<iq type='result' id='conf_1' xmlns='jabber:client'><conference ready='true' xmlns='http://jitsi.org/protocol/focus'/></iq>",
    ],
];

const CONFIRM_JOIN: &str = "<presence from='demo@muc.test.local/kerm1234' xmlns='jabber:client'><x xmlns='http://jabber.org/protocol/muc#user'><status code='110'/></x></presence>";
const REJECT_JOIN: &str = "<presence from='demo@muc.test.local/kerm1234' type='error' xmlns='jabber:client'><error type='cancel'><not-authorized xmlns='urn:ietf:params:xml:ns:xmpp-stanzas'/></error></presence>";

fn room_probe_config(addr: SocketAddr) -> Result<MeetSessionConfig, MeetRtError> {
    Ok(MeetSessionConfig {
        ws_base: format!("ws://{addr}/xmpp-websocket"),
        xmpp_domain: "test.local".to_owned(),
        muc_domain: "muc.test.local".to_owned(),
        focus_jid: "focus.test.local".to_owned(),
        endpoint_id: EndpointId::parse("kerm1234")?,
        ..MeetSessionConfig::production(RoomName::parse("demo")?, DisplayName::parse("Me")?)
    })
}

const OCCUPANT_TARGET: &str = r#"to="demo@muc.test.local/kerm1234""#;
type RoomSocket = tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>;

async fn accept_room_probe(listener: TcpListener, admission: &'static str) -> Option<RoomSocket> {
    let (stream, _) = listener.accept().await.ok()?;
    let mut ws = accept_hdr_async(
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
    .ok()?;

    replay_room_probe_handshake(&mut ws).await?;
    let Message::Text(join) = ws.next().await?.ok()? else {
        return None;
    };
    if !join.starts_with("<presence ") || !join.contains(OCCUPANT_TARGET) {
        return None;
    }
    ws.send(Message::Text(admission.into())).await.ok()?;
    Some(ws)
}

async fn replay_room_probe_handshake(ws: &mut RoomSocket) -> Option<()> {
    for replies in HANDSHAKE_REPLIES {
        ws.next().await?.ok()?;
        for reply in *replies {
            ws.send(Message::Text((*reply).into())).await.ok()?;
        }
    }
    Some(())
}

fn spawn_room_probe_server(listener: TcpListener, admission: &'static str) -> JoinHandle<bool> {
    tokio::spawn(async move {
        let Some(mut ws) = accept_room_probe(listener, admission).await else {
            return false;
        };
        observe_room_presence(&mut ws).await
    })
}

async fn observe_room_presence(ws: &mut RoomSocket) -> bool {
    let mut saw_update = false;
    while let Some(Ok(Message::Text(txt))) = ws.next().await {
        if !txt.starts_with("<presence ") || !txt.contains(OCCUPANT_TARGET) {
            continue;
        }
        if txt.contains("type=\"unavailable\"") {
            return saw_update;
        }
        saw_update |= txt.contains("<audiomuted>false</audiomuted>");
    }
    false
}

#[tokio::test]
async fn session_effects_use_the_same_occupant_for_join_updates_and_leave()
-> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let cfg = room_probe_config(listener.local_addr()?)?;
    let server = spawn_room_probe_server(listener, CONFIRM_JOIN);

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

    dispatch_effects(
        &mut ctx,
        vec![
            Effect::SendMeetCommand(MeetCommand::SetAudioMuted(false)),
            Effect::DisconnectSession,
        ],
    )
    .await;
    assert!(ctx.active_session.is_none());

    let saw_unavailable = timeout(Duration::from_secs(2), server).await??;
    assert!(saw_unavailable);
    Ok(())
}

fn managed_voice_probe(
    tx: mpsc::Sender<Action>,
    generation: u64,
) -> (VoiceHandle, oneshot::Receiver<()>, oneshot::Sender<()>) {
    let (stopped, worker_stopped) = oneshot::channel();
    let (consumed, event_consumed) = oneshot::channel();
    let handle = VoiceHandle::spawn(
        tx,
        move |events, mut commands| async move {
            assert!(matches!(commands.recv().await, Some(VoiceCommand::Stop)));
            events
                .send(VoiceEvent::StateChanged(VoiceState::Connected {
                    relayed: false,
                }))
                .await
                .unwrap_or_else(|_| unreachable!());
            event_consumed.await.unwrap_or_else(|_| unreachable!());
            stopped.send(()).unwrap_or_else(|()| unreachable!());
        },
        move |event| Action::Voice { generation, event },
    );
    (handle, worker_stopped, consumed)
}

fn spawn_disconnect_probe(
    listener: TcpListener,
    close: oneshot::Receiver<()>,
) -> JoinHandle<Result<(), &'static str>> {
    tokio::spawn(async move {
        let ws = accept_room_probe(listener, CONFIRM_JOIN)
            .await
            .ok_or("room handshake failed")?;
        close.await.map_err(|_| "test did not drop signaling")?;
        drop(ws);
        Ok(())
    })
}

async fn wait_for_room_admission(
    state: &mut AppState,
    rx: &mut mpsc::Receiver<Action>,
) -> Result<(), &'static str> {
    while let Some(action) = rx.recv().await {
        let joined = matches!(
            action,
            Action::Meet {
                event: MeetEvent::JoinedRoom { .. },
                ..
            }
        );
        // Apply the admission state privately to keep recents on disk out of the test.
        assert_eq!(!reduce(state, action).is_empty(), joined);
        if joined {
            return Ok(());
        }
    }
    Err("no joined room event")
}

async fn reduce_signaling_disconnect(
    state: &mut AppState,
    rx: &mut mpsc::Receiver<Action>,
) -> Result<Vec<Effect>, &'static str> {
    while let Some(action) = rx.recv().await {
        let effects = reduce(state, action);
        if state.connection == ConnectionState::Disconnected {
            return Ok(effects);
        }
    }
    Err("signaling EOF did not reach the app")
}

async fn reduce_late_voice_result(
    state: &mut AppState,
    rx: &mut mpsc::Receiver<Action>,
    previous_generation: u64,
) -> Result<(), &'static str> {
    let action = rx
        .recv()
        .await
        .ok_or("missing result from stopped voice worker")?;
    assert!(matches!(
        action,
        Action::Voice {
            generation,
            event: VoiceEvent::StateChanged(VoiceState::Connected { relayed: false }),
        } if generation == previous_generation
    ));
    assert_eq!(reduce(state, action), Vec::new());
    Ok(())
}

#[tokio::test]
async fn signaling_eof_stops_managed_media_and_ignores_its_late_result()
-> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let cfg = room_probe_config(listener.local_addr()?)?;
    let (drop_signaling, close) = oneshot::channel();
    let server = spawn_disconnect_probe(listener, close);
    let (mut state, mut ctx, mut rx) =
        init_runtime_session(ConfigStore::new(), MeetConfig::default(), None).await;
    let generation = state.begin_room_join("demo".to_owned());
    ctx.active_session = Some(spawn_session_handle(cfg, generation, ctx.tx.clone()));
    timeout(
        Duration::from_secs(3),
        wait_for_room_admission(&mut state, &mut rx),
    )
    .await??;
    assert_eq!(state.connection, ConnectionState::Connected);

    state.active_jingle_sid = Some("active-session".to_owned());
    state.voice_state = VoiceState::Connected { relayed: false };
    let voice_generation = state.voice_generation;
    let (handle, worker_stopped, event_consumed) =
        managed_voice_probe(ctx.tx.clone(), voice_generation);
    ctx.active_voice = Some(handle);
    drop_signaling
        .send(())
        .map_err(|()| "server already closed")?;

    let stop_effect = timeout(
        Duration::from_secs(2),
        reduce_signaling_disconnect(&mut state, &mut rx),
    )
    .await??;
    assert_eq!(stop_effect, [Effect::StopVoice]);
    assert_ne!(state.voice_generation, voice_generation);

    let handle_late_result = async {
        reduce_late_voice_result(&mut state, &mut rx, voice_generation).await?;
        event_consumed
            .send(())
            .map_err(|()| "voice worker exited before forwarding its result")?;
        worker_stopped
            .await
            .map_err(|_| "voice worker did not finish cleanly")
    };
    let ((), worker_result) = timeout(Duration::from_secs(1), async {
        tokio::join!(dispatch_effects(&mut ctx, stop_effect), handle_late_result)
    })
    .await?;
    worker_result?;
    assert!(ctx.active_voice.is_none());
    assert_eq!(state.voice_state, VoiceState::Disconnected);
    timeout(Duration::from_secs(2), server).await???;
    Ok(())
}

#[tokio::test]
async fn rejected_room_admission_uses_the_french_banner() -> Result<(), Box<dyn std::error::Error>>
{
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let cfg = room_probe_config(listener.local_addr()?)?;
    let server = spawn_room_probe_server(listener, REJECT_JOIN);
    let mut state = AppState::new(ThemePreset::default(), "Me".to_owned(), Vec::new());
    let generation = state.begin_room_join("demo".to_owned());
    let (tx, mut rx) = mpsc::channel(16);
    let _handle = spawn_session_handle(cfg, generation, tx);

    timeout(Duration::from_secs(3), async {
        while let Some(action) = rx.recv().await {
            let _locale = TestLocaleGuard::set("fr");
            assert_eq!(reduce(&mut state, action), Vec::new());
            if state.connection == ConnectionState::Disconnected {
                break;
            }
        }
    })
    .await?;
    assert_eq!(
        state.banner.as_deref(),
        Some("La salle a refusé la demande de connexion.")
    );
    assert_eq!(state.recent_rooms, Vec::<String>::new());
    assert!(!timeout(Duration::from_secs(2), server).await??);
    Ok(())
}
