//! Loopback runtime tests for `kerm-meet` room admission and presence lifecycle.

use std::{net::SocketAddr, time::Duration};

use futures_util::{SinkExt, StreamExt};
use kerm_core::{KermPaths, UpdateCheckFrequency};
use kerm_meet_media::{VoiceCommand, VoiceEvent, VoiceState};
use kerm_meet_rt::{
    ConnectionState, DisplayName, EndpointId, MeetCommand, MeetEvent, MeetRtError,
    MeetSessionConfig, RoomName,
};
use kerm_tui::ThemePreset;
use tempfile::TempDir;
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

fn isolated_config_store() -> std::io::Result<(TempDir, ConfigStore)> {
    let dir = tempfile::tempdir()?;
    let store = ConfigStore::from_paths(KermPaths::from_dir(dir.path().to_path_buf(), false));
    Ok((dir, store))
}

fn test_meet_config() -> MeetConfig {
    let mut cfg = MeetConfig::default();
    cfg.ui.update_check = UpdateCheckFrequency::Off;
    cfg
}

#[tokio::test]
async fn session_effects_use_the_same_occupant_for_join_updates_and_leave()
-> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let cfg = room_probe_config(listener.local_addr()?)?;
    let server = spawn_room_probe_server(listener, CONFIRM_JOIN);

    let (_dir, _state, mut ctx, mut rx) = default_runtime_session().await?;
    ctx.session_generation = 1;
    ctx.active_session = Some(spawn_session_handle(cfg, 1, ctx.tx.clone()));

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

type RuntimeSession = (TempDir, AppState, RuntimeContext, mpsc::Receiver<Action>);

async fn test_runtime_session(launch: super::LaunchOptions) -> std::io::Result<RuntimeSession> {
    let (dir, store) = isolated_config_store()?;
    let (state, ctx, rx) = init_runtime_session(
        store,
        test_meet_config(),
        (
            kerm_tui::ThemeRegistry::builtin(),
            kerm_tui::KeymapRegistry::built_in(),
        ),
        launch,
    )
    .await;
    Ok((dir, state, ctx, rx))
}

async fn default_runtime_session() -> std::io::Result<RuntimeSession> {
    test_runtime_session(super::LaunchOptions::default()).await
}

#[tokio::test]
async fn signaling_eof_stops_managed_media_and_ignores_its_late_result()
-> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let cfg = room_probe_config(listener.local_addr()?)?;
    let (drop_signaling, close) = oneshot::channel();
    let server = spawn_disconnect_probe(listener, close);
    let (_dir, mut state, mut ctx, mut rx) = default_runtime_session().await?;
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
async fn rejected_room_admission_reports_error_banner() -> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let cfg = room_probe_config(listener.local_addr()?)?;
    let server = spawn_room_probe_server(listener, REJECT_JOIN);
    let mut state = AppState::new(ThemePreset::default(), "Me".to_owned(), Vec::new());
    let generation = state.begin_room_join("demo".to_owned());
    let (tx, mut rx) = mpsc::channel(16);
    let _handle = spawn_session_handle(cfg, generation, tx);

    timeout(Duration::from_secs(3), async {
        while let Some(action) = rx.recv().await {
            let _locale = TestLocaleGuard::set("en");
            assert_eq!(reduce(&mut state, action), Vec::new());
            if state.connection == ConnectionState::Disconnected {
                break;
            }
        }
    })
    .await?;
    assert_eq!(
        state.banner.as_deref(),
        Some("The room rejected the join request.")
    );
    assert_eq!(state.recent_rooms, Vec::<String>::new());
    assert!(!timeout(Duration::from_secs(2), server).await??);
    Ok(())
}

async fn assert_chat_send_failed_and_restored(
    state: &mut AppState,
    ctx: &mut RuntimeContext,
    rx: &mut mpsc::Receiver<Action>,
    effects: Vec<Effect>,
    expected_banner: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    dispatch_effects(ctx, effects).await;
    let failure = timeout(Duration::from_secs(1), rx.recv())
        .await?
        .ok_or("missing chat send failure action")?;
    assert_eq!(reduce(state, failure), Vec::new());
    assert_eq!(state.banner.as_deref(), Some(expected_banner));
    assert_eq!(state.composer_text(), "retry me");
    Ok(())
}

#[tokio::test]
async fn send_chat_without_active_or_open_session_reports_error_and_restores_composer_for_retry()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::event::{KeyCode, KeyEvent, Modifiers};
    use rust_i18n::t;

    let (_dir, mut state, mut ctx, mut rx) = default_runtime_session().await?;
    let generation = state.begin_room_join("demo".to_owned());
    ctx.session_generation = generation;
    state.room_focus = crate::state::RoomFocus::Chat;
    let _locale = TestLocaleGuard::set("en");
    let expected_banner = t!(
        "error.message_send_failed",
        reason = t!("error.message_send_disconnected")
    )
    .into_owned();
    let enter = || Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE));
    let expected_effect = vec![Effect::SendMeetCommand(MeetCommand::SendChat(
        "retry me".to_owned(),
    ))];

    // Case 1: missing active session (`active_session == None`).
    state.replace_composer_text("retry me");
    let effects = reduce(&mut state, enter());
    assert_eq!(effects, expected_effect);
    assert_eq!(state.composer_text(), "");
    assert_chat_send_failed_and_restored(&mut state, &mut ctx, &mut rx, effects, &expected_banner)
        .await?;

    // Pressing Enter immediately clears the stale banner and retries sending the restored message.
    let retry_effects = reduce(&mut state, enter());
    assert_eq!(retry_effects, expected_effect);
    assert!(state.banner.is_none());

    // Case 2: active session exists, but its command receiver has already closed.
    ctx.active_session = Some(super::handles::SessionHandle::spawn(
        ctx.tx.clone(),
        |_ev_tx, cmd_rx| async move { drop(cmd_rx) },
        move |event| Action::Meet { generation, event },
    ));
    tokio::task::yield_now().await;
    assert_chat_send_failed_and_restored(
        &mut state,
        &mut ctx,
        &mut rx,
        retry_effects,
        &expected_banner,
    )
    .await
}

#[expect(
    clippy::future_not_send,
    reason = "termina 0.3 EventStream filter lacks + Send + Sync; TUI loop runs on main thread"
)]
async fn assert_clean_spinner_restart(
    rx: &mut mpsc::Receiver<Action>,
    events: &mut super::UiEventStream,
    tick: &mut super::UiTickTimer,
    hd_video: &mut super::HdVideoRenderer,
    state: &mut AppState,
) {
    assert!(state.needs_tick());

    // Polling right away must NOT immediately fire an overdue tick.
    let early = timeout(
        kerm_tui::UI_TICK_INTERVAL / 2,
        super::poll_ui_event(rx, events, tick, hd_video, state),
    )
    .await;
    assert!(
        early.is_err(),
        "spinner tick fired immediately after idle instead of waiting a full period"
    );

    // After completing the first full period, exactly one tick fires.
    let first = timeout(
        kerm_tui::UI_TICK_INTERVAL,
        super::poll_ui_event(rx, events, tick, hd_video, state),
    )
    .await;
    assert!(
        matches!(first, Ok(super::LoopEvent::Action(Action::Tick))),
        "expected first spinner tick after one period"
    );

    // Immediately after the first tick, no overdue burst tick may fire.
    let burst = timeout(
        kerm_tui::UI_TICK_INTERVAL / 2,
        super::poll_ui_event(rx, events, tick, hd_video, state),
    )
    .await;
    assert!(
        burst.is_err(),
        "overdue spinner tick burst immediately after first tick"
    );
}

#[tokio::test(start_paused = true)]
async fn spinner_timer_waits_full_period_without_burst_after_idle() {
    let mut state = AppState::new(ThemePreset::default(), "Me".to_owned(), Vec::new());
    assert!(!state.needs_tick());

    let (_tx, mut rx) = mpsc::channel(4);
    let mut events = super::UiEventStream::Pending;
    let mut hd_video = super::HdVideoRenderer::default();
    let mut tick = super::UiTickTimer::new();

    // Advance through a long initial idle while `!state.needs_tick()`.
    let idle = timeout(
        kerm_tui::UI_TICK_INTERVAL * 10,
        super::poll_ui_event(&mut rx, &mut events, &mut tick, &mut hd_video, &mut state),
    )
    .await;
    assert!(idle.is_err());

    // Begin a join so the spinner becomes active (`state.needs_tick() == true`).
    let generation = state.begin_room_join("demo".to_owned());
    let _ = reduce(
        &mut state,
        Action::Meet {
            generation,
            event: MeetEvent::ConnectionChanged(ConnectionState::Connecting),
        },
    );
    assert_clean_spinner_restart(&mut rx, &mut events, &mut tick, &mut hd_video, &mut state).await;

    // Transition back to idle (`Connected`), sit idle across many periods, then re-arm spinner.
    let _ = reduce(
        &mut state,
        Action::Meet {
            generation,
            event: MeetEvent::ConnectionChanged(ConnectionState::Connected),
        },
    );
    assert!(!state.needs_tick());
    let second_idle = timeout(
        kerm_tui::UI_TICK_INTERVAL * 10,
        super::poll_ui_event(&mut rx, &mut events, &mut tick, &mut hd_video, &mut state),
    )
    .await;
    assert!(second_idle.is_err());
    assert!(!tick.armed);

    // Start connecting voice to re-activate the spinner; it must wait a full period again.
    state.voice_state = VoiceState::Connecting;
    assert_clean_spinner_restart(&mut rx, &mut events, &mut tick, &mut hd_video, &mut state).await;
}

#[tokio::test(start_paused = true)]
async fn spinner_timer_does_not_burst_after_active_stall() {
    let mut state = AppState::new(ThemePreset::default(), "Me".to_owned(), Vec::new());
    state.voice_state = VoiceState::Connecting;

    let (_tx, mut rx) = mpsc::channel(4);
    let mut events = super::UiEventStream::Pending;
    let mut hd_video = super::HdVideoRenderer::default();
    let mut tick = super::UiTickTimer::new();

    // Arm the timer, then stall for 10 periods without polling.
    assert_clean_spinner_restart(&mut rx, &mut events, &mut tick, &mut hd_video, &mut state).await;
    tokio::time::advance(kerm_tui::UI_TICK_INTERVAL * 10).await;

    // At most one overdue tick fires, and the next tick waits a full period without bursting.
    let overdue = timeout(
        Duration::from_millis(1),
        super::poll_ui_event(&mut rx, &mut events, &mut tick, &mut hd_video, &mut state),
    )
    .await;
    assert!(matches!(
        overdue,
        Ok(super::LoopEvent::Action(Action::Tick))
    ));
    let burst = timeout(
        kerm_tui::UI_TICK_INTERVAL / 2,
        super::poll_ui_event(&mut rx, &mut events, &mut tick, &mut hd_video, &mut state),
    )
    .await;
    assert!(
        burst.is_err(),
        "overdue spinner ticks burst after an active stall"
    );
}

#[tokio::test]
async fn initial_jwt_is_one_shot_and_ignored_without_initial_room()
-> Result<(), Box<dyn std::error::Error>> {
    let jwt = kerm_core::BearerToken::parse("eyJhbGciOiJIUzI1NiJ9.payload.sig")?;

    // Without initial_room, pending_initial_jwt must not be retained for later manual joins.
    let (_dir1, _state, ctx, _rx) = test_runtime_session(super::LaunchOptions {
        initial_room: None,
        initial_jwt: Some(jwt.clone()),
        ..super::LaunchOptions::default()
    })
    .await?;
    assert!(ctx.pending_initial_jwt.is_none());
    assert!(ctx.last_connect_jwt.is_none());

    // With initial_room, the JWT is consumed by the initial Connect dispatch and never reused.
    let (_dir2, _state, mut ctx, _rx) = test_runtime_session(super::LaunchOptions {
        initial_room: Some("standup-dev".to_owned()),
        initial_jwt: Some(jwt),
        ..super::LaunchOptions::default()
    })
    .await?;
    assert!(ctx.pending_initial_jwt.is_none());
    assert_eq!(
        ctx.last_connect_jwt.as_deref(),
        Some("eyJhbGciOiJIUzI1NiJ9.payload.sig")
    );
    super::effects::shutdown_sessions(&mut ctx).await;
    Ok(())
}

#[tokio::test]
async fn failed_initial_room_or_code_clears_pending_jwt_and_initial_subject()
-> Result<(), Box<dyn std::error::Error>> {
    let jwt = kerm_core::BearerToken::parse("eyJhbGciOiJIUzI1NiJ9.payload.sig")?;

    // Invalid initial room fails local validation immediately -> must clear JWT and subject.
    let (_dir1, state, ctx, _rx) = test_runtime_session(super::LaunchOptions {
        initial_room: Some("!!!invalid!!!".to_owned()),
        subject: Some("#ops".to_owned()),
        initial_jwt: Some(jwt.clone()),
        ..super::LaunchOptions::default()
    })
    .await?;
    assert!(ctx.pending_initial_jwt.is_none());
    assert!(state.launch.initial_subject.is_none());

    // Failing 10-digit code lookup -> must also clear JWT and subject.
    let (_dir2, mut state, mut ctx, _rx) = test_runtime_session(super::LaunchOptions {
        initial_room: Some("123-4567-890".to_owned()),
        subject: Some("#ops".to_owned()),
        initial_jwt: Some(jwt),
        ..super::LaunchOptions::default()
    })
    .await?;
    let fx = reduce(
        &mut state,
        Action::MeetingCodeResolved {
            generation: 1,
            result: Err("Meeting code not found".to_owned()),
        },
    );
    dispatch_effects(&mut ctx, fx).await;
    assert!(ctx.pending_initial_jwt.is_none());
    assert!(state.launch.initial_subject.is_none());
    Ok(())
}

async fn recv_camera_status(
    rx: &mut mpsc::Receiver<Action>,
    limit: Duration,
) -> Result<(u64, kerm_meet_media::CameraDeviceStatus), Box<dyn std::error::Error>> {
    let found = timeout(limit, async {
        while let Some(action) = rx.recv().await {
            if let Action::Voice {
                generation,
                event: VoiceEvent::CameraStatusChanged(status),
            } = action
            {
                return Some((generation, status));
            }
        }
        None
    })
    .await?
    .ok_or("voice channel closed before camera status arrived")?;
    Ok(found)
}

fn minimal_voice_config(state: &AppState) -> kerm_meet_media::VoiceSessionConfig {
    kerm_meet_media::VoiceSessionConfig {
        offer: kerm_meet_rt::JingleOffer {
            sid: "sid-1".to_owned(),
            from: "focus@test.local".to_owned(),
            iq_id: "iq-1".to_owned(),
            initiator: "focus@test.local".to_owned(),
            bundle_group: Vec::new(),
            contents: Vec::new(),
        },
        extdisco: Vec::new(),
        input_device: None,
        output_device: None,
        camera_device: None,
        initial_muted: true,
        initial_video_muted: false,
        initial_video_constraints: state.desired_video_constraints(),
    }
}

#[tokio::test]
async fn solo_camera_toggle_emits_camera_status_and_does_not_hang_without_active_voice()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_meet_media::CameraDeviceStatus;
    use kerm_tui::event::{KeyCode, KeyEvent, Modifiers};

    let (_dir, mut state, mut ctx, mut rx) = default_runtime_session().await?;
    let _generation = state.begin_room_join("solo-cam".to_owned());
    ctx.voice_generation = state.voice_generation;
    state.room_focus = crate::state::RoomFocus::Controls;
    assert!(ctx.active_voice.is_none() && ctx.local_preview.is_none());

    let toggle_cam = || Action::Key(KeyEvent::new(KeyCode::Char('v'), Modifiers::NONE));
    let on_fx = reduce(&mut state, toggle_cam());
    assert!(!state.local_media.video_muted);
    dispatch_effects(&mut ctx, on_fx).await;
    assert!(ctx.local_preview.is_some());

    let (gen_id, status) = recv_camera_status(&mut rx, Duration::from_secs(4)).await?;
    assert_eq!(gen_id, state.voice_generation);
    assert!(matches!(status, CameraDeviceStatus::Active { .. }));

    let _ = reduce(
        &mut state,
        Action::Voice {
            generation: gen_id,
            event: VoiceEvent::CameraStatusChanged(status),
        },
    );
    assert!(!state.local_media.video_muted);
    let off_fx = reduce(&mut state, toggle_cam());
    dispatch_effects(&mut ctx, off_fx).await;
    let idle = recv_camera_status(&mut rx, Duration::from_secs(2)).await?;
    assert_eq!(idle, (state.voice_generation, CameraDeviceStatus::Idle));

    super::effects::shutdown_sessions(&mut ctx).await;
    assert!(ctx.local_preview.is_none());
    Ok(())
}

#[tokio::test]
async fn solo_camera_preview_stops_on_disconnect_stop_voice_and_voice_handoff()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_meet_media::CameraDeviceStatus;

    let (_dir, mut state, mut ctx, _rx) = default_runtime_session().await?;
    let _generation = state.begin_room_join("solo-handoff".to_owned());
    ctx.voice_generation = state.voice_generation;

    let select_cam = Effect::SendVoiceCommand(VoiceCommand::SelectCamera(Some("USB".to_owned())));
    dispatch_effects(&mut ctx, vec![select_cam]).await;
    assert!(ctx.local_preview.is_none());

    let unmute = Effect::SendVoiceCommand(VoiceCommand::SetVideoMuted(false));
    let switch = Effect::SendVoiceCommand(VoiceCommand::SelectCamera(Some("USB".to_owned())));
    dispatch_effects(&mut ctx, vec![unmute, switch]).await;
    assert!(ctx.local_preview.is_some());

    dispatch_effects(&mut ctx, vec![Effect::StopVoice]).await;
    assert!(ctx.local_preview.is_none());

    dispatch_effects(
        &mut ctx,
        vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoMuted(false))],
    )
    .await;
    assert!(ctx.local_preview.is_some());

    let next_gen = state.voice_generation.wrapping_add(1);
    let start_voice = Effect::StartVoice {
        generation: next_gen,
        config: Box::new(minimal_voice_config(&state)),
    };
    dispatch_effects(&mut ctx, vec![start_voice]).await;
    assert!(ctx.local_preview.is_none() && ctx.active_voice.is_some());
    assert_eq!(ctx.voice_generation, next_gen);

    state.local_media.video_muted = true;
    state.camera_status = CameraDeviceStatus::Idle;
    let voice_gen = state.voice_generation;
    let late = Action::Voice {
        generation: voice_gen,
        event: VoiceEvent::CameraStatusChanged(CameraDeviceStatus::Active {
            name: "Late Cam".to_owned(),
        }),
    };
    let _ = reduce(&mut state, late);
    assert_eq!(state.camera_status, CameraDeviceStatus::Idle);

    dispatch_effects(&mut ctx, vec![Effect::DisconnectSession]).await;
    assert!(ctx.local_preview.is_none() && ctx.active_voice.is_none());
    Ok(())
}

#[tokio::test]
async fn select_camera_after_unavailable_auto_mute_does_not_restart_solo_preview()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_meet_media::CameraDeviceStatus;

    let (_dir, mut state, mut ctx, _rx) = default_runtime_session().await?;
    let _generation = state.begin_room_join("solo-unavail".to_owned());
    ctx.voice_generation = state.voice_generation;

    // Start solo preview while unmuted.
    state.apply_local_camera_muted(false);
    ctx.video_muted = state.local_media.video_muted;
    dispatch_effects(
        &mut ctx,
        vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoMuted(false))],
    )
    .await;
    assert!(ctx.local_preview.is_some());

    // Camera emits Unavailable -> reducer auto-mutes `local_media.video_muted = true`.
    let voice_gen = state.voice_generation;
    let _ = reduce(
        &mut state,
        Action::Voice {
            generation: voice_gen,
            event: VoiceEvent::CameraStatusChanged(CameraDeviceStatus::Unavailable {
                reason: "busy".to_owned(),
            }),
        },
    );
    assert!(state.local_media.video_muted);

    // Sync video_muted (as `apply_loop_event` does) and select a camera via `/camera`.
    ctx.video_muted = state.local_media.video_muted;
    dispatch_effects(
        &mut ctx,
        vec![Effect::SendVoiceCommand(VoiceCommand::SelectCamera(Some(
            "USB".to_owned(),
        )))],
    )
    .await;
    assert!(
        ctx.local_preview.is_none(),
        "SelectCamera while auto-muted must clear stale preview without reopening webcam"
    );
    Ok(())
}

#[tokio::test]
async fn signaling_disconnect_while_solo_with_camera_stops_preview_and_bumps_generation()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_meet_media::CameraDeviceStatus;

    let (_dir, mut state, mut ctx, _rx) = default_runtime_session().await?;
    let session_gen = state.begin_room_join("solo-disc".to_owned());
    let initial_voice_gen = state.voice_generation;
    ctx.voice_generation = initial_voice_gen;
    state.connection = ConnectionState::Connected;
    state.apply_local_camera_muted(false);
    state.camera_status = CameraDeviceStatus::Active {
        name: "Solo Cam".to_owned(),
    };
    state.set_local_video_frame(kerm_tui::RgbaFrame {
        width: 2,
        height: 2,
        rgba: vec![255; 16],
    });
    dispatch_effects(
        &mut ctx,
        vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoMuted(false))],
    )
    .await;
    assert!(ctx.local_preview.is_some());

    let effects = reduce(
        &mut state,
        Action::Meet {
            generation: session_gen,
            event: MeetEvent::ConnectionChanged(ConnectionState::Disconnected),
        },
    );
    assert_eq!(effects, vec![Effect::StopVoice]);
    assert!(state.local_video_frame.is_none());
    assert_eq!(state.camera_status, CameraDeviceStatus::Idle);
    assert_ne!(state.voice_generation, initial_voice_gen);

    dispatch_effects(&mut ctx, effects).await;
    assert!(ctx.local_preview.is_none());
    Ok(())
}

#[tokio::test]
async fn signaling_disconnect_after_jingle_terminated_still_stops_solo_preview()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_meet_media::CameraDeviceStatus;

    let (_dir, mut state, mut ctx, _rx) = default_runtime_session().await?;
    let session_gen = state.begin_room_join("solo-post-jingle".to_owned());
    state.connection = ConnectionState::Connected;
    state.voice_state = VoiceState::Disconnected;
    state.apply_local_camera_muted(false);
    state.camera_status = CameraDeviceStatus::Active {
        name: "Solo Cam".to_owned(),
    };
    state.set_local_video_frame(kerm_tui::RgbaFrame {
        width: 2,
        height: 2,
        rgba: vec![255; 16],
    });
    let initial_voice_gen = state.voice_generation;
    ctx.voice_generation = initial_voice_gen;
    dispatch_effects(
        &mut ctx,
        vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoMuted(false))],
    )
    .await;
    assert!(ctx.local_preview.is_some());

    let effects = reduce(
        &mut state,
        Action::Meet {
            generation: session_gen,
            event: MeetEvent::ConnectionChanged(ConnectionState::Disconnected),
        },
    );
    assert_eq!(effects, vec![Effect::StopVoice]);
    assert!(state.local_video_frame.is_none());
    assert_eq!(state.camera_status, CameraDeviceStatus::Idle);
    assert_ne!(state.voice_generation, initial_voice_gen);

    dispatch_effects(&mut ctx, effects).await;
    assert!(ctx.local_preview.is_none());
    Ok(())
}

#[tokio::test]
async fn loopback_override_skips_startup_whats_new_and_updates()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::UiConfigStore;

    let (_dir, store) = isolated_config_store()?;
    let pending = kerm_core::UpdateState {
        pending_changelog: Some(kerm_core::PendingChangelog {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            body: "Release notes".to_owned(),
        }),
        ..kerm_core::UpdateState::default()
    };
    kerm_core::update::save_update_state(&store.kerm_paths().update_state_path(), &pending)?;

    let launch = super::LaunchOptions {
        endpoints: super::EndpointOverrides::from_cli(Some("ws://127.0.0.1:8080/xmpp-websocket"))?,
        ..super::LaunchOptions::default()
    };
    let (state, _ctx, _rx) = init_runtime_session(
        store,
        MeetConfig::default(),
        (
            kerm_tui::ThemeRegistry::default(),
            kerm_tui::KeymapRegistry::default(),
        ),
        launch,
    )
    .await;
    assert_eq!(state.overlay, crate::state::Overlay::None);
    Ok(())
}

#[tokio::test]
async fn loopback_override_skips_hardware_and_remote_code_resolution()
-> Result<(), Box<dyn std::error::Error>> {
    let (_dir, _state, mut ctx, mut rx) = test_runtime_session(super::LaunchOptions {
        endpoints: super::EndpointOverrides::from_cli(Some("ws://127.0.0.1:8080/xmpp-websocket"))?,
        ..super::LaunchOptions::default()
    })
    .await?;

    ctx.fake_io = false;
    dispatch_effects(
        &mut ctx,
        vec![
            Effect::SendVoiceCommand(VoiceCommand::SetVideoMuted(false)),
            Effect::LoadAudioDevices { generation: 7 },
            Effect::LoadCameraDevices { generation: 8 },
            Effect::ResolveMeetingCode {
                generation: 9,
                digits: "1234567890".to_owned(),
            },
        ],
    )
    .await;
    assert!(ctx.local_preview.is_none() && ctx.active_voice.is_none());
    assert!(matches!(
        rx.try_recv()?,
        Action::AudioDevicesLoaded { generation: 7, .. }
    ));
    assert!(matches!(
        rx.try_recv()?,
        Action::CameraDevicesLoaded { generation: 8, .. }
    ));
    assert!(matches!(
        rx.try_recv()?,
        Action::MeetingCodeResolved {
            generation: 9,
            result: Err(_)
        }
    ));
    Ok(())
}

#[tokio::test]
async fn install_update_activates_and_clears_progress() -> Result<(), Box<dyn std::error::Error>> {
    let (_dir, _state, mut ctx, mut rx) = default_runtime_session().await?;
    ctx.fake_io = false;
    let release = Box::new(kerm_core::update::ReleaseInfo {
        version: "9.9.9".to_owned(),
        tag_name: "v9.9.9".to_owned(),
        html_url: "https://github.com/skarab42/kerm/releases/tag/v9.9.9".to_owned(),
        body: String::new(),
        asset_name: "kerm-meet.zip".to_owned(),
        asset_url: "http://invalid.test/kerm-meet.zip".to_owned(),
        checksum_url: "http://invalid.test/kerm-meet.zip.sha256".to_owned(),
    });

    assert_eq!(ctx.progress.active_count(), 0);
    dispatch_effects(&mut ctx, vec![Effect::InstallUpdate(release)]).await;
    assert_eq!(ctx.progress.active_count(), 1);

    let action = timeout(Duration::from_secs(3), rx.recv()).await?;
    assert!(matches!(
        action,
        Some(Action::Update(kerm_core::UpdateEvent::InstallCompleted(
            Err(_)
        )))
    ));
    assert_eq!(ctx.progress.active_count(), 0);
    Ok(())
}
