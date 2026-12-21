//! Deterministic loopback WebSocket tests for `kerm_chat_rt::run_session`.
#![expect(
    clippy::let_underscore_must_use,
    reason = "loopback WebSocket test servers ignore expected peer disconnects during teardown"
)]

use std::{
    net::TcpListener as StdTcpListener,
    sync::{
        Arc, Once,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use kerm_chat_api::{BearerToken, ChatClient, HostResolver, Subdomain};
use kerm_chat_rt::{
    ConnectionState, EventScope, PusherConfig, RealtimeCommand, RealtimeEvent,
    WorkspaceSubscription, run_session,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::{mpsc, oneshot},
    time::timeout,
};
use tokio_tungstenite::{accept_async, tungstenite::Message};
use tracing_subscriber::EnvFilter;
use url::Url;
use uuid::Uuid;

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

fn spawn_http_responder(
    respond: impl Fn() -> String + Send + Sync + 'static,
) -> Result<Url, std::io::Error> {
    let std_listener = StdTcpListener::bind("127.0.0.1:0")?;
    std_listener.set_nonblocking(true)?;
    let addr = std_listener.local_addr()?;
    let listener = TcpListener::from_std(std_listener)?;

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = [0_u8; 2048];
            let _ = stream.read(&mut buf).await;
            let resp = respond();
            let _ = stream.write_all(resp.as_bytes()).await;
            let _ = stream.flush().await;
        }
    });

    Url::parse(&format!("http://{addr}")).map_err(std::io::Error::other)
}

fn spawn_auth_server() -> Result<Url, std::io::Error> {
    spawn_http_responder(|| {
        let body = r#"{"auth":"kchat-key:sig"}"#;
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    })
}

fn make_api_client(auth_url: Url) -> Result<ChatClient, Box<dyn std::error::Error>> {
    init_test_tracing();
    let token = BearerToken::parse("ik_realtime_test_token")?;
    let resolver = HostResolver::with_overrides(auth_url.clone(), auth_url);
    Ok(ChatClient::with_resolver(&token, resolver)?)
}

async fn recv_until_domain(
    rx: &mut mpsc::Receiver<RealtimeEvent>,
) -> Result<EventScope, Box<dyn std::error::Error>> {
    let found = timeout(Duration::from_secs(3), async {
        while let Some(ev) = rx.recv().await {
            if let RealtimeEvent::Domain { scope, .. } = ev {
                return Some(scope);
            }
        }
        None
    })
    .await?;
    found.ok_or_else(|| "channel closed before domain event".into())
}

#[tokio::test]
async fn dropped_cmd_tx_does_not_starve_incoming_frames() -> Result<(), Box<dyn std::error::Error>>
{
    let ws_listener = TcpListener::bind("127.0.0.1:0").await?;
    let ws_addr = ws_listener.local_addr()?;
    let auth_url = spawn_auth_server()?;

    let server_task = tokio::spawn(async move {
        if let Ok((stream, _)) = ws_listener.accept().await
            && let Ok(mut ws) = accept_async(stream).await
        {
            let established = r#"{"event":"pusher:connection_established","data":"{\"socket_id\":\"1.2\",\"activity_timeout\":60}"}"#;
            let _ = ws.send(Message::Text(established.into())).await;
            let posted = r#"{"event":"posted","channel":"private-team.t1","data":"{}"}"#;
            let _ = ws.send(Message::Text(posted.into())).await;
            let _ = ws.next().await;
        }
    });

    let api = make_api_client(auth_url)?;
    let mut cfg = PusherConfig::new(Vec::new());
    cfg.ws_url_override = Some(Url::parse(&format!("ws://{ws_addr}"))?);

    let (tx, mut rx) = mpsc::channel(16);
    let (cmd_tx, mut cmd_rx) = mpsc::channel(4);
    drop(cmd_tx);

    let client_task = tokio::spawn(async move {
        run_session(&api, &cfg, &tx, &mut cmd_rx).await;
    });

    let scope = recv_until_domain(&mut rx).await?;
    assert_eq!(scope, EventScope::Posts);

    drop(rx);
    let _ = timeout(Duration::from_secs(2), client_task).await;
    server_task.abort();
    Ok(())
}

async fn spawn_recording_ws_server()
-> Result<(Url, mpsc::Receiver<String>, tokio::task::JoinHandle<()>), Box<dyn std::error::Error>> {
    let ws_listener = TcpListener::bind("127.0.0.1:0").await?;
    let ws_addr = ws_listener.local_addr()?;
    let (frames_tx, frames_rx) = mpsc::channel::<String>(16);

    let handle = tokio::spawn(async move {
        if let Ok((stream, _)) = ws_listener.accept().await
            && let Ok(mut ws) = accept_async(stream).await
        {
            let established = r#"{"event":"pusher:connection_established","data":"{\"socket_id\":\"9.9\",\"activity_timeout\":60}"}"#;
            let _ = ws.send(Message::Text(established.into())).await;
            while let Some(Ok(Message::Text(text))) = ws.next().await {
                if frames_tx.send(text.to_string()).await.is_err() {
                    break;
                }
            }
        }
    });

    Ok((Url::parse(&format!("ws://{ws_addr}"))?, frames_rx, handle))
}

#[tokio::test]
async fn watch_channel_and_send_typing_emit_expected_frames()
-> Result<(), Box<dyn std::error::Error>> {
    let (ws_url, mut frames_rx, server_task) = spawn_recording_ws_server().await?;
    let api = make_api_client(spawn_auth_server()?)?;
    let channel_id = Uuid::parse_str("550e8400-e29b-41d4-a716-446655440020")?;
    let user_id = Uuid::parse_str("550e8400-e29b-41d4-a716-446655440010")?;
    let sub = Subdomain::parse("acme")?;

    let mut cfg = PusherConfig::new(vec![WorkspaceSubscription {
        subdomain: sub.clone(),
        team_id: Uuid::nil(),
        team_user_id: user_id,
        ik_user_id: 42,
    }]);
    cfg.ws_url_override = Some(ws_url);

    let (tx, rx) = mpsc::channel(32);
    let (cmd_tx, mut cmd_rx) = mpsc::channel(8);
    let client_task = tokio::spawn(async move {
        run_session(&api, &cfg, &tx, &mut cmd_rx).await;
    });

    cmd_tx
        .send(RealtimeCommand::WatchChannel {
            subdomain: sub,
            channel_id,
        })
        .await?;
    cmd_tx
        .send(RealtimeCommand::SendTyping {
            channel_id,
            parent_id: None,
            user_id,
        })
        .await?;

    let (mut saw_presence_sub, mut saw_typing) = (false, false);
    let _ = timeout(Duration::from_secs(3), async {
        while let Some(frame) = frames_rx.recv().await {
            saw_presence_sub |=
                frame.contains("pusher:subscribe") && frame.contains(&channel_id.to_string());
            if frame.contains("client-user_typing") && frame.contains(&user_id.to_string()) {
                saw_typing = true;
                break;
            }
        }
    })
    .await;

    assert!(saw_presence_sub && saw_typing);
    drop(rx);
    let _ = timeout(Duration::from_secs(2), client_task).await;
    server_task.abort();
    Ok(())
}

#[tokio::test]
async fn stalled_handshake_times_out_and_triggers_reconnect()
-> Result<(), Box<dyn std::error::Error>> {
    let ws_listener = TcpListener::bind("127.0.0.1:0").await?;
    let ws_addr = ws_listener.local_addr()?;
    let auth_url = spawn_auth_server()?;

    let server_task = tokio::spawn(async move {
        if let Ok((stream, _)) = ws_listener.accept().await
            && let Ok(mut ws) = accept_async(stream).await
        {
            let _ = ws.next().await;
        }
    });

    let api = make_api_client(auth_url)?;
    let mut cfg = PusherConfig::new(Vec::new());
    cfg.ws_url_override = Some(Url::parse(&format!("ws://{ws_addr}"))?);
    cfg.handshake_timeout = Duration::from_millis(80);

    let (tx, mut rx) = mpsc::channel(16);
    let (_cmd_tx, mut cmd_rx) = mpsc::channel(4);
    let client_task = tokio::spawn(async move {
        run_session(&api, &cfg, &tx, &mut cmd_rx).await;
    });

    let saw_reconnecting = timeout(Duration::from_secs(2), async {
        while let Some(ev) = rx.recv().await {
            if matches!(
                ev,
                RealtimeEvent::Connection(ConnectionState::Reconnecting { .. })
            ) {
                return true;
            }
        }
        false
    })
    .await?;

    assert!(saw_reconnecting);
    drop(rx);
    let _ = timeout(Duration::from_secs(2), client_task).await;
    server_task.abort();
    Ok(())
}

fn spawn_toggleable_auth_server(fail_auth: Arc<AtomicBool>) -> Result<Url, std::io::Error> {
    spawn_http_responder(move || {
        if fail_auth.load(Ordering::SeqCst) {
            "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_owned()
        } else {
            let body = r#"{"auth":"kchat-key:sig"}"#;
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        }
    })
}

async fn wait_for_event(
    rx: &mut mpsc::Receiver<RealtimeEvent>,
    pred: impl Fn(&RealtimeEvent) -> bool,
) -> Result<bool, tokio::time::error::Elapsed> {
    timeout(Duration::from_secs(2), async {
        while let Some(ev) = rx.recv().await {
            if pred(&ev) {
                return true;
            }
        }
        false
    })
    .await
}

async fn spawn_reconnect_ws_server() -> Result<
    (
        Url,
        mpsc::Receiver<(usize, String)>,
        tokio::task::JoinHandle<()>,
    ),
    Box<dyn std::error::Error>,
> {
    let ws_listener = TcpListener::bind("127.0.0.1:0").await?;
    let ws_addr = ws_listener.local_addr()?;
    let (frames_tx, frames_rx) = mpsc::channel::<(usize, String)>(32);

    let handle = tokio::spawn(async move {
        for conn_idx in 0..2_usize {
            let Ok((stream, _)) = ws_listener.accept().await else {
                break;
            };
            let Ok(mut ws) = accept_async(stream).await else {
                break;
            };
            let est = r#"{"event":"pusher:connection_established","data":"{\"socket_id\":\"5.5\",\"activity_timeout\":60}"}"#;
            let _ = ws.send(Message::Text(est.into())).await;
            while let Some(Ok(Message::Text(text))) = ws.next().await {
                let s = text.to_string();
                let is_ping = s.contains("pusher:ping");
                let _ = frames_tx.send((conn_idx, s)).await;
                if conn_idx == 0 && is_ping {
                    let _ = ws.next().await;
                    break;
                }
            }
        }
    });
    Ok((Url::parse(&format!("ws://{ws_addr}"))?, frames_rx, handle))
}

#[tokio::test]
async fn failed_watch_auth_does_not_lock_in_channel_and_allows_retry()
-> Result<(), Box<dyn std::error::Error>> {
    let (ws_url, mut frames_rx, server_task) = spawn_recording_ws_server().await?;
    let fail_auth = Arc::new(AtomicBool::new(true));
    let api = make_api_client(spawn_toggleable_auth_server(Arc::clone(&fail_auth))?)?;
    let (ch, user_id, sub) = (
        Uuid::from_u128(0xAA),
        Uuid::from_u128(0xBB),
        Subdomain::parse("acme")?,
    );
    let mut cfg = PusherConfig::new(Vec::new());
    cfg.ws_url_override = Some(ws_url);
    let (tx, mut rx) = mpsc::channel(32);
    let (cmd_tx, mut cmd_rx) = mpsc::channel(8);
    let client_task = tokio::spawn(async move { run_session(&api, &cfg, &tx, &mut cmd_rx).await });

    cmd_tx
        .send(RealtimeCommand::WatchChannel {
            subdomain: sub.clone(),
            channel_id: ch,
        })
        .await?;
    assert!(wait_for_event(&mut rx, |e| matches!(e, RealtimeEvent::Warning(_))).await?);

    cmd_tx
        .send(RealtimeCommand::SendTyping {
            channel_id: ch,
            parent_id: None,
            user_id,
        })
        .await?;
    assert!(
        timeout(Duration::from_millis(80), frames_rx.recv())
            .await
            .is_err()
    );

    fail_auth.store(false, Ordering::SeqCst);
    cmd_tx
        .send(RealtimeCommand::WatchChannel {
            subdomain: sub,
            channel_id: ch,
        })
        .await?;
    let frame = timeout(Duration::from_secs(2), frames_rx.recv()).await?;
    assert!(frame.is_some_and(|f| f.contains("pusher:subscribe") && f.contains(&ch.to_string())));

    drop(rx);
    let _ = timeout(Duration::from_secs(2), client_task).await;
    server_task.abort();
    Ok(())
}

async fn collect_frames_until(frames_rx: &mut mpsc::Receiver<String>, needle: &str) -> Vec<String> {
    let mut frames = Vec::new();
    let _ = timeout(Duration::from_secs(2), async {
        while let Some(f) = frames_rx.recv().await {
            let done = f.contains(needle);
            frames.push(f);
            if done {
                break;
            }
        }
    })
    .await;
    frames
}

#[tokio::test]
async fn switch_watch_channel_unsubscribes_previous_and_ignores_stale_typing()
-> Result<(), Box<dyn std::error::Error>> {
    let (ws_url, mut frames_rx, server_task) = spawn_recording_ws_server().await?;
    let api = make_api_client(spawn_auth_server()?)?;
    let (ch_a, ch_b, user_id) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
    let sub = Subdomain::parse("acme")?;
    let mut cfg = PusherConfig::new(Vec::new());
    cfg.ws_url_override = Some(ws_url);
    let (tx, rx) = mpsc::channel(32);
    let (cmd_tx, mut cmd_rx) = mpsc::channel(8);
    let client_task = tokio::spawn(async move { run_session(&api, &cfg, &tx, &mut cmd_rx).await });

    for cmd in [
        RealtimeCommand::WatchChannel {
            subdomain: sub.clone(),
            channel_id: ch_a,
        },
        RealtimeCommand::WatchChannel {
            subdomain: sub,
            channel_id: ch_b,
        },
        RealtimeCommand::SendTyping {
            channel_id: ch_a,
            parent_id: None,
            user_id,
        },
        RealtimeCommand::SendTyping {
            channel_id: ch_b,
            parent_id: None,
            user_id,
        },
    ] {
        cmd_tx.send(cmd).await?;
    }

    let frames = collect_frames_until(&mut frames_rx, "client-user_typing").await;
    let has = |ev: &str, id: Uuid| {
        frames
            .iter()
            .any(|f| f.contains(ev) && f.contains(&id.to_string()))
    };
    assert!(has("pusher:unsubscribe", ch_a));
    assert!(has("pusher:subscribe", ch_b));
    assert!(!has("client-user_typing", ch_a));
    assert!(has("client-user_typing", ch_b));

    drop(rx);
    let _ = timeout(Duration::from_secs(2), client_task).await;
    server_task.abort();
    Ok(())
}

async fn collect_conn_frames_until(
    frames_rx: &mut mpsc::Receiver<(usize, String)>,
    target_conn: usize,
    needle: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    let _ = timeout(Duration::from_secs(3), async {
        while let Some((conn_idx, frame)) = frames_rx.recv().await {
            if conn_idx == target_conn {
                let done = frame.contains(needle);
                out.push(frame);
                if done {
                    break;
                }
            }
        }
    })
    .await;
    out
}

#[tokio::test]
async fn heartbeat_ping_and_pong_timeout_trigger_reconnect_and_resubscribe_latest_channel()
-> Result<(), Box<dyn std::error::Error>> {
    let (ws_url, mut frames_rx, server_task) = spawn_reconnect_ws_server().await?;
    let api = make_api_client(spawn_auth_server()?)?;
    let (ch_a, ch_b, sub) = (
        Uuid::from_u128(0x10),
        Uuid::from_u128(0x20),
        Subdomain::parse("acme")?,
    );
    let mut cfg = PusherConfig::new(Vec::new());
    cfg.ws_url_override = Some(ws_url);
    cfg.activity_timeout_override = Some(Duration::from_millis(40));
    cfg.pong_timeout = Duration::from_millis(40);
    let (tx, mut rx) = mpsc::channel(32);
    let (cmd_tx, mut cmd_rx) = mpsc::channel(8);
    let client_task = tokio::spawn(async move { run_session(&api, &cfg, &tx, &mut cmd_rx).await });

    cmd_tx
        .send(RealtimeCommand::WatchChannel {
            subdomain: sub.clone(),
            channel_id: ch_a,
        })
        .await?;
    assert!(
        wait_for_event(&mut rx, |e| matches!(
            e,
            RealtimeEvent::Connection(ConnectionState::Reconnecting { .. })
        ))
        .await?
    );

    cmd_tx
        .send(RealtimeCommand::WatchChannel {
            subdomain: sub,
            channel_id: ch_b,
        })
        .await?;
    let conn1_frames = collect_conn_frames_until(&mut frames_rx, 1, &ch_b.to_string()).await;
    assert!(
        conn1_frames
            .iter()
            .any(|f| f.contains("pusher:subscribe") && f.contains(&ch_b.to_string()))
    );
    assert!(!conn1_frames.iter().any(|f| f.contains(&ch_a.to_string())));

    drop(rx);
    let _ = timeout(Duration::from_secs(2), client_task).await;
    server_task.abort();
    Ok(())
}

#[tokio::test]
async fn incoming_client_user_typing_emits_realtime_typing_event()
-> Result<(), Box<dyn std::error::Error>> {
    let ws_listener = TcpListener::bind("127.0.0.1:0").await?;
    let ws_addr = ws_listener.local_addr()?;
    let ch = Uuid::from_u128(0x30);
    let user_id = Uuid::from_u128(0x31);

    let server_task = tokio::spawn(async move {
        if let Ok((stream, _)) = ws_listener.accept().await
            && let Ok(mut ws) = accept_async(stream).await
        {
            let established = r#"{"event":"pusher:connection_established","data":"{\"socket_id\":\"7.7\",\"activity_timeout\":60}"}"#;
            let _ = ws.send(Message::Text(established.into())).await;
            let typing = format!(
                r#"{{"event":"client-user_typing","channel":"presence-channel.{ch}","data":{{"channel_id":"{ch}","user_id":"{user_id}"}}}}"#
            );
            let _ = ws.send(Message::Text(typing.into())).await;
            let _ = ws.next().await;
        }
    });

    let api = make_api_client(spawn_auth_server()?)?;
    let mut cfg = PusherConfig::new(Vec::new());
    cfg.ws_url_override = Some(Url::parse(&format!("ws://{ws_addr}"))?);
    let (tx, mut rx) = mpsc::channel(16);
    let (_cmd_tx, mut cmd_rx) = mpsc::channel(4);
    let client_task = tokio::spawn(async move {
        run_session(&api, &cfg, &tx, &mut cmd_rx).await;
    });

    let got = timeout(Duration::from_secs(2), async {
        while let Some(ev) = rx.recv().await {
            if let RealtimeEvent::Typing {
                channel_id,
                parent_id,
                user_id: uid,
            } = ev
            {
                return Some((channel_id, parent_id, uid));
            }
        }
        None
    })
    .await?;
    assert_eq!(got, Some((ch, None, user_id)));

    drop(rx);
    let _ = timeout(Duration::from_secs(2), client_task).await;
    server_task.abort();
    Ok(())
}

#[tokio::test]
async fn immediate_close_after_handshake_does_not_reset_backoff()
-> Result<(), Box<dyn std::error::Error>> {
    let ws_listener = TcpListener::bind("127.0.0.1:0").await?;
    let ws_addr = ws_listener.local_addr()?;

    let server_task = tokio::spawn(async move {
        for _ in 0..3 {
            let Ok((stream, _)) = ws_listener.accept().await else {
                break;
            };
            let Ok(mut ws) = accept_async(stream).await else {
                break;
            };
            let established = r#"{"event":"pusher:connection_established","data":"{\"socket_id\":\"8.8\",\"activity_timeout\":60}"}"#;
            let _ = ws.send(Message::Text(established.into())).await;
            let _ = ws.send(Message::Close(None)).await;
        }
    });

    let api = make_api_client(spawn_auth_server()?)?;
    let mut cfg = PusherConfig::new(Vec::new());
    cfg.ws_url_override = Some(Url::parse(&format!("ws://{ws_addr}"))?);
    let (tx, mut rx) = mpsc::channel(32);
    let (_cmd_tx, mut cmd_rx) = mpsc::channel(4);
    let client_task = tokio::spawn(async move {
        run_session(&api, &cfg, &tx, &mut cmd_rx).await;
    });

    let mut reconnects = Vec::new();
    let _ = timeout(Duration::from_secs(5), async {
        while let Some(ev) = rx.recv().await {
            if let RealtimeEvent::Connection(ConnectionState::Reconnecting {
                attempt,
                delay_secs,
            }) = ev
            {
                reconnects.push((attempt, delay_secs));
                if reconnects.len() >= 2 {
                    break;
                }
            }
        }
    })
    .await;

    assert_eq!(reconnects.len(), 2);
    assert_eq!(reconnects[0], (1, 1));
    assert_eq!(reconnects[1].0, 2);
    assert!((1..=2).contains(&reconnects[1].1));

    drop(rx);
    let _ = timeout(Duration::from_secs(2), client_task).await;
    server_task.abort();
    Ok(())
}

fn spawn_transient_then_ok_auth_server(fail_count: usize) -> Result<Url, std::io::Error> {
    let hits = Arc::new(AtomicUsize::new(0));
    spawn_http_responder(move || {
        let idx = hits.fetch_add(1, Ordering::SeqCst);
        if idx < fail_count {
            "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_owned()
        } else {
            let body = r#"{"auth":"kchat-key:sig"}"#;
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        }
    })
}

async fn spawn_multi_handshake_ws_server(
    connections: usize,
) -> Result<(Url, tokio::task::JoinHandle<()>), Box<dyn std::error::Error>> {
    let ws_listener = TcpListener::bind("127.0.0.1:0").await?;
    let ws_addr = ws_listener.local_addr()?;
    let handle = tokio::spawn(async move {
        for _ in 0..connections {
            let Ok((stream, _)) = ws_listener.accept().await else {
                break;
            };
            let Ok(mut ws) = accept_async(stream).await else {
                break;
            };
            let est = r#"{"event":"pusher:connection_established","data":"{\"socket_id\":\"3.3\",\"activity_timeout\":60}"}"#;
            let _ = ws.send(Message::Text(est.into())).await;
            while let Some(Ok(_)) = ws.next().await {}
        }
    });
    Ok((Url::parse(&format!("ws://{ws_addr}"))?, handle))
}

#[tokio::test]
async fn transient_503_broadcasting_auth_skips_connected_and_recovers_on_retry()
-> Result<(), Box<dyn std::error::Error>> {
    let (ws_url, server_task) = spawn_multi_handshake_ws_server(2).await?;
    let api = make_api_client(spawn_transient_then_ok_auth_server(1)?)?;
    let mut cfg = PusherConfig::new(vec![WorkspaceSubscription {
        subdomain: Subdomain::parse("acme")?,
        team_id: Uuid::from_u128(1),
        team_user_id: Uuid::from_u128(2),
        ik_user_id: 7,
    }]);
    cfg.ws_url_override = Some(ws_url);

    let (tx, mut rx) = mpsc::channel(32);
    let (_cmd_tx, mut cmd_rx) = mpsc::channel(4);
    let client_task = tokio::spawn(async move { run_session(&api, &cfg, &tx, &mut cmd_rx).await });

    let mut states = Vec::new();
    let _ = timeout(Duration::from_secs(4), async {
        while let Some(ev) = rx.recv().await {
            if let RealtimeEvent::Connection(state) = ev {
                let done = state == ConnectionState::Connected;
                states.push(state);
                if done {
                    break;
                }
            }
        }
    })
    .await;

    let reconnect_pos = states
        .iter()
        .position(|s| matches!(s, ConnectionState::Reconnecting { .. }));
    let connected_pos = states.iter().position(|s| *s == ConnectionState::Connected);
    assert!(reconnect_pos.is_some() && connected_pos.is_some() && reconnect_pos < connected_pos);

    drop(rx);
    let _ = timeout(Duration::from_secs(2), client_task).await;
    server_task.abort();
    Ok(())
}

fn spawn_forbidden_auth_server(hits: Arc<AtomicUsize>) -> Result<Url, std::io::Error> {
    spawn_http_responder(move || {
        hits.fetch_add(1, Ordering::SeqCst);
        "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
    })
}

async fn spawn_backpressure_ping_ws_server() -> Result<
    (
        Url,
        mpsc::Sender<()>,
        mpsc::Receiver<String>,
        tokio::task::JoinHandle<()>,
    ),
    Box<dyn std::error::Error>,
> {
    let ws_listener = TcpListener::bind("127.0.0.1:0").await?;
    let ws_addr = ws_listener.local_addr()?;
    let (step_tx, mut step_rx) = mpsc::channel::<()>(2);
    let (pong_tx, pong_rx) = mpsc::channel::<String>(4);
    let handle = tokio::spawn(async move {
        if let Ok((stream, _)) = ws_listener.accept().await
            && let Ok(mut ws) = accept_async(stream).await
        {
            let est = r#"{"event":"pusher:connection_established","data":"{\"socket_id\":\"9.9\",\"activity_timeout\":60}"}"#;
            let _ = ws.send(Message::Text(est.into())).await;
            if step_rx.recv().await.is_some() {
                let posted = r#"{"event":"posted","channel":"private-team.t1","data":"{}"}"#;
                let _ = ws.send(Message::Text(posted.into())).await;
            }
            if step_rx.recv().await.is_some() {
                let ping = r#"{"event":"pusher:ping","data":{}}"#;
                let _ = ws.send(Message::Text(ping.into())).await;
                while let Some(Ok(Message::Text(text))) = ws.next().await {
                    let _ = pong_tx.send(text.to_string()).await;
                    if text.contains("pusher:pong") {
                        break;
                    }
                }
            }
        }
    });
    Ok((
        Url::parse(&format!("ws://{ws_addr}"))?,
        step_tx,
        pong_rx,
        handle,
    ))
}

#[tokio::test]
async fn watch_channel_403_does_not_stall_pump_when_consumer_is_full()
-> Result<(), Box<dyn std::error::Error>> {
    let (ws_url, step_tx, mut pong_rx, server_task) = spawn_backpressure_ping_ws_server().await?;
    let auth_hits = Arc::new(AtomicUsize::new(0));
    let api = make_api_client(spawn_forbidden_auth_server(Arc::clone(&auth_hits))?)?;
    let mut cfg = PusherConfig::new(Vec::new());
    cfg.ws_url_override = Some(ws_url);
    let (tx, mut rx) = mpsc::channel(1);
    let (cmd_tx, mut cmd_rx) = mpsc::channel(4);
    let client_task = tokio::spawn(async move { run_session(&api, &cfg, &tx, &mut cmd_rx).await });

    assert!(
        wait_for_event(&mut rx, |e| matches!(
            e,
            RealtimeEvent::Connection(ConnectionState::Connected)
        ))
        .await?
    );
    // Fill `tx` (capacity 1) without draining `rx`, then trigger a 403 WatchChannel auth.
    step_tx.send(()).await?;
    tokio::time::sleep(Duration::from_millis(50)).await;
    cmd_tx
        .send(RealtimeCommand::WatchChannel {
            subdomain: Subdomain::parse("acme")?,
            channel_id: Uuid::from_u128(0x403),
        })
        .await?;
    timeout(Duration::from_secs(2), async {
        while auth_hits.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;

    // Pump must still respond to server pings immediately despite full consumer channel.
    step_tx.send(()).await?;
    let pong = timeout(Duration::from_secs(2), pong_rx.recv()).await?;
    assert!(pong.is_some_and(|frame| frame.contains("pusher:pong")));

    drop(rx);
    let _ = timeout(Duration::from_secs(2), client_task).await;
    server_task.abort();
    Ok(())
}

async fn spawn_closing_ws_server(
    close_first_n: usize,
) -> Result<(Url, tokio::task::JoinHandle<()>), Box<dyn std::error::Error>> {
    let ws_listener = TcpListener::bind("127.0.0.1:0").await?;
    let ws_addr = ws_listener.local_addr()?;
    let handle = tokio::spawn(async move {
        for conn_idx in 0..=close_first_n {
            let Ok((stream, _)) = ws_listener.accept().await else {
                break;
            };
            let Ok(mut ws) = accept_async(stream).await else {
                break;
            };
            let est = r#"{"event":"pusher:connection_established","data":"{\"socket_id\":\"10.1\",\"activity_timeout\":60}"}"#;
            let _ = ws.send(Message::Text(est.into())).await;
            if conn_idx < close_first_n {
                let _ = ws.send(Message::Close(None)).await;
            } else {
                while let Some(Ok(_)) = ws.next().await {}
            }
        }
    });
    Ok((Url::parse(&format!("ws://{ws_addr}"))?, handle))
}

#[tokio::test]
async fn wake_interrupts_reconnect_backoff_and_resets_attempt_counter()
-> Result<(), Box<dyn std::error::Error>> {
    let (ws_url, server_task) = spawn_closing_ws_server(3).await?;
    let api = make_api_client(spawn_auth_server()?)?;
    let mut cfg = PusherConfig::new(Vec::new());
    cfg.ws_url_override = Some(ws_url);
    let (tx, mut rx) = mpsc::channel(32);
    let (cmd_tx, mut cmd_rx) = mpsc::channel(8);
    let client_task = tokio::spawn(async move { run_session(&api, &cfg, &tx, &mut cmd_rx).await });

    // Wait until attempt 2 enters reconnect backoff (1s-2s window), then wake immediately.
    assert!(
        wait_for_event(&mut rx, |e| matches!(
            e,
            RealtimeEvent::Connection(ConnectionState::Reconnecting { attempt: 2, .. })
        ))
        .await?
    );
    let woke_at = tokio::time::Instant::now();
    cmd_tx.send(RealtimeCommand::Wake).await?;

    // Because `Wake` resets backoff and skips the sleep, connection 2 connects rapidly and its
    // immediate close schedules attempt 1 again.
    let saw_reset_attempt = timeout(Duration::from_millis(800), async {
        while let Some(ev) = rx.recv().await {
            if matches!(
                ev,
                RealtimeEvent::Connection(ConnectionState::Reconnecting { attempt: 1, .. })
            ) {
                return true;
            }
        }
        false
    })
    .await?;
    assert!(saw_reset_attempt);
    assert!(woke_at.elapsed() < Duration::from_millis(800));

    drop(rx);
    let _ = timeout(Duration::from_secs(2), client_task).await;
    server_task.abort();
    Ok(())
}

#[tokio::test]
async fn wake_while_connected_probes_immediately_and_detects_dead_socket()
-> Result<(), Box<dyn std::error::Error>> {
    let (ws_url, mut frames_rx, server_task) = spawn_recording_ws_server().await?;
    let api = make_api_client(spawn_auth_server()?)?;
    let mut cfg = PusherConfig::new(Vec::new());
    cfg.ws_url_override = Some(ws_url);
    cfg.activity_timeout_override = Some(Duration::from_secs(60));
    cfg.pong_timeout = Duration::from_millis(80);

    let (tx, mut rx) = mpsc::channel(32);
    let (cmd_tx, mut cmd_rx) = mpsc::channel(8);
    let client_task = tokio::spawn(async move { run_session(&api, &cfg, &tx, &mut cmd_rx).await });

    assert!(
        wait_for_event(&mut rx, |e| matches!(
            e,
            RealtimeEvent::Connection(ConnectionState::Connected)
        ))
        .await?
    );

    // Send two back-to-back Wake commands; only one ping probe should be sent while awaiting pong.
    cmd_tx.send(RealtimeCommand::Wake).await?;
    cmd_tx.send(RealtimeCommand::Wake).await?;

    let frame = timeout(Duration::from_millis(500), frames_rx.recv()).await?;
    assert!(frame.is_some_and(|f| f.contains("pusher:ping")));

    // Server never replies with pusher:pong -> pong_timeout triggers reconnect quickly.
    assert!(
        timeout(Duration::from_millis(500), async {
            while let Some(ev) = rx.recv().await {
                if matches!(
                    ev,
                    RealtimeEvent::Connection(ConnectionState::Reconnecting { .. })
                ) {
                    return true;
                }
            }
            false
        })
        .await?
    );
    assert!(
        frames_rx.try_recv().is_err(),
        "second Wake while awaiting pong must not send a duplicate ping"
    );

    drop(rx);
    let _ = timeout(Duration::from_secs(2), client_task).await;
    server_task.abort();
    Ok(())
}

#[tokio::test]
async fn dropping_event_receiver_sends_graceful_ws_close_frame()
-> Result<(), Box<dyn std::error::Error>> {
    let ws_listener = TcpListener::bind("127.0.0.1:0").await?;
    let ws_addr = ws_listener.local_addr()?;
    let (close_tx, close_rx) = oneshot::channel::<()>();

    let server_task = tokio::spawn(async move {
        let mut close_tx = Some(close_tx);
        if let Ok((stream, _)) = ws_listener.accept().await
            && let Ok(mut ws) = accept_async(stream).await
        {
            let est = r#"{"event":"pusher:connection_established","data":"{\"socket_id\":\"11.1\",\"activity_timeout\":60}"}"#;
            let _ = ws.send(Message::Text(est.into())).await;
            while let Some(Ok(msg)) = ws.next().await {
                if matches!(msg, Message::Close(_)) {
                    if let Some(tx) = close_tx.take() {
                        let _ = tx.send(());
                    }
                    break;
                }
            }
        }
    });

    let api = make_api_client(spawn_auth_server()?)?;
    let mut cfg = PusherConfig::new(Vec::new());
    cfg.ws_url_override = Some(Url::parse(&format!("ws://{ws_addr}"))?);
    let (tx, mut rx) = mpsc::channel(16);
    let (_cmd_tx, mut cmd_rx) = mpsc::channel(4);
    let client_task = tokio::spawn(async move { run_session(&api, &cfg, &tx, &mut cmd_rx).await });

    assert!(
        wait_for_event(&mut rx, |e| matches!(
            e,
            RealtimeEvent::Connection(ConnectionState::Connected)
        ))
        .await?
    );

    drop(rx);
    timeout(Duration::from_secs(2), client_task).await??;
    timeout(Duration::from_secs(2), close_rx).await??;
    server_task.abort();
    Ok(())
}

#[tokio::test]
async fn run_session_sets_and_clears_x_socket_id_on_chat_client()
-> Result<(), Box<dyn std::error::Error>> {
    let ws_listener = TcpListener::bind("127.0.0.1:0").await?;
    let ws_addr = ws_listener.local_addr()?;

    let server_task = tokio::spawn(async move {
        if let Ok((stream, _)) = ws_listener.accept().await
            && let Ok(mut ws) = accept_async(stream).await
        {
            let est = r#"{"event":"pusher:connection_established","data":"{\"socket_id\":\"777.888\",\"activity_timeout\":60}"}"#;
            let _ = ws.send(Message::Text(est.into())).await;
            while let Some(Ok(_)) = ws.next().await {}
        }
    });

    let api = make_api_client(spawn_auth_server()?)?;
    let api_observer = api.clone();
    assert_eq!(api_observer.socket_id(), None);

    let mut cfg = PusherConfig::new(Vec::new());
    cfg.ws_url_override = Some(Url::parse(&format!("ws://{ws_addr}"))?);
    let (tx, mut rx) = mpsc::channel(16);
    let (_cmd_tx, mut cmd_rx) = mpsc::channel(4);
    let client_task = tokio::spawn(async move { run_session(&api, &cfg, &tx, &mut cmd_rx).await });

    assert!(
        wait_for_event(&mut rx, |e| matches!(
            e,
            RealtimeEvent::Connection(ConnectionState::Connected)
        ))
        .await?
    );
    assert_eq!(api_observer.socket_id().as_deref(), Some("777.888"));

    drop(rx);
    timeout(Duration::from_secs(2), client_task).await??;
    assert_eq!(api_observer.socket_id(), None);
    server_task.abort();
    Ok(())
}

async fn spawn_sub_error_ws_server(
    target_ch: String,
) -> Result<(Url, mpsc::Receiver<String>, tokio::task::JoinHandle<()>), Box<dyn std::error::Error>>
{
    let ws_listener = TcpListener::bind("127.0.0.1:0").await?;
    let ws_addr = ws_listener.local_addr()?;
    let (sub_tx, sub_rx) = mpsc::channel::<String>(16);
    let handle = tokio::spawn(async move {
        if let Ok((stream, _)) = ws_listener.accept().await
            && let Ok(mut ws) = accept_async(stream).await
        {
            let est = r#"{"event":"pusher:connection_established","data":"{\"socket_id\":\"6.1\",\"activity_timeout\":60}"}"#;
            let _ = ws.send(Message::Text(est.into())).await;
            while let Some(Ok(Message::Text(text))) = ws.next().await {
                let s = text.to_string();
                let is_target_sub = s.contains("pusher:subscribe") && s.contains(&target_ch);
                let _ = sub_tx.send(s).await;
                if is_target_sub {
                    let err_frame = format!(
                        r#"{{"event":"pusher:subscription_error","channel":"{target_ch}","data":{{"type":"AuthError","status":500}}}}"#
                    );
                    let _ = ws.send(Message::Text(err_frame.into())).await;
                }
            }
        }
    });
    Ok((Url::parse(&format!("ws://{ws_addr}"))?, sub_rx, handle))
}

#[tokio::test]
async fn pusher_subscription_error_emits_warning_and_schedules_bounded_resubscribe()
-> Result<(), Box<dyn std::error::Error>> {
    let team_id = Uuid::from_u128(0x61);
    let team_ch = format!("private-team.{team_id}");
    let (ws_url, mut sub_rx, server_task) = spawn_sub_error_ws_server(team_ch.clone()).await?;

    let api = make_api_client(spawn_auth_server()?)?;
    let mut cfg = PusherConfig::new(vec![WorkspaceSubscription {
        subdomain: Subdomain::parse("acme")?,
        team_id,
        team_user_id: Uuid::from_u128(0x62),
        ik_user_id: 9,
    }]);
    cfg.ws_url_override = Some(ws_url);
    cfg.subscription_retry_delay = Duration::from_millis(30);
    cfg.max_subscription_retries = 2;

    let (tx, mut rx) = mpsc::channel(32);
    let (_cmd_tx, mut cmd_rx) = mpsc::channel(4);
    let client_task = tokio::spawn(async move { run_session(&api, &cfg, &tx, &mut cmd_rx).await });

    assert!(
        wait_for_event(&mut rx, |e| matches!(
            e,
            RealtimeEvent::Warning(msg) if msg.contains("subscription error") && msg.contains(&team_ch)
        ))
        .await?
    );

    let mut team_sub_count = 0_usize;
    let _ = timeout(Duration::from_millis(350), async {
        while let Some(frame) = sub_rx.recv().await {
            if frame.contains("pusher:subscribe") && frame.contains(&team_ch) {
                team_sub_count += 1;
            }
        }
    })
    .await;
    assert_eq!(team_sub_count, 3);

    drop(rx);
    let _ = timeout(Duration::from_secs(2), client_task).await;
    server_task.abort();
    Ok(())
}

#[tokio::test]
async fn transient_watch_channel_503_retries_automatically_and_recovers()
-> Result<(), Box<dyn std::error::Error>> {
    let (ws_url, mut frames_rx, server_task) = spawn_recording_ws_server().await?;
    let api = make_api_client(spawn_transient_then_ok_auth_server(1)?)?;
    let (ch, user_id, sub) = (
        Uuid::from_u128(0x65),
        Uuid::from_u128(0x66),
        Subdomain::parse("acme")?,
    );

    let mut cfg = PusherConfig::new(Vec::new());
    cfg.ws_url_override = Some(ws_url);
    cfg.subscription_retry_delay = Duration::from_millis(40);
    cfg.max_subscription_retries = 2;

    let (tx, mut rx) = mpsc::channel(32);
    let (cmd_tx, mut cmd_rx) = mpsc::channel(8);
    let client_task = tokio::spawn(async move { run_session(&api, &cfg, &tx, &mut cmd_rx).await });

    cmd_tx
        .send(RealtimeCommand::WatchChannel {
            subdomain: sub,
            channel_id: ch,
        })
        .await?;
    assert!(wait_for_event(&mut rx, |e| matches!(e, RealtimeEvent::Warning(_))).await?);

    // Without sending another WatchChannel command, the transient 503 should automatically retry.
    let sub_frame = timeout(Duration::from_secs(2), frames_rx.recv()).await?;
    assert!(
        sub_frame.is_some_and(|f| f.contains("pusher:subscribe") && f.contains(&ch.to_string()))
    );

    // Once recovered, SendTyping on the watched channel must be forwarded.
    cmd_tx
        .send(RealtimeCommand::SendTyping {
            channel_id: ch,
            parent_id: None,
            user_id,
        })
        .await?;
    let typing_frame = timeout(Duration::from_secs(2), frames_rx.recv()).await?;
    assert!(typing_frame.is_some_and(|f| f.contains("client-user_typing")));

    drop(rx);
    let _ = timeout(Duration::from_secs(2), client_task).await;
    server_task.abort();
    Ok(())
}

async fn spawn_thread_typing_ws_server(
    ch: Uuid,
    root_id: Uuid,
    peer_id: Uuid,
) -> Result<(Url, mpsc::Receiver<String>, tokio::task::JoinHandle<()>), Box<dyn std::error::Error>>
{
    let ws_listener = TcpListener::bind("127.0.0.1:0").await?;
    let ws_addr = ws_listener.local_addr()?;
    let (frames_tx, frames_rx) = mpsc::channel::<String>(16);
    let handle = tokio::spawn(async move {
        if let Ok((stream, _)) = ws_listener.accept().await
            && let Ok(mut ws) = accept_async(stream).await
        {
            let est = r#"{"event":"pusher:connection_established","data":"{\"socket_id\":\"7.9\",\"activity_timeout\":60}"}"#;
            let _ = ws.send(Message::Text(est.into())).await;
            let incoming_typing = format!(
                r#"{{"event":"client-user_typing","channel":"presence-channel.{ch}","data":{{"action":"client-user_typing","seq":1,"data":{{"channel_id":"{ch}","parent_id":"{root_id}","user_id":"{peer_id}"}}}}}}"#
            );
            let _ = ws.send(Message::Text(incoming_typing.into())).await;
            while let Some(Ok(Message::Text(text))) = ws.next().await {
                if frames_tx.send(text.to_string()).await.is_err() {
                    break;
                }
            }
        }
    });
    Ok((Url::parse(&format!("ws://{ws_addr}"))?, frames_rx, handle))
}

#[tokio::test]
async fn thread_scoped_typing_roundtrips_parent_id_and_increments_seq()
-> Result<(), Box<dyn std::error::Error>> {
    let (ch, root_id, user_id, peer_id) = (
        Uuid::from_u128(0x70),
        Uuid::from_u128(0x71),
        Uuid::from_u128(0x72),
        Uuid::from_u128(0x73),
    );
    let (ws_url, mut frames_rx, server_task) =
        spawn_thread_typing_ws_server(ch, root_id, peer_id).await?;
    let api = make_api_client(spawn_auth_server()?)?;
    let mut cfg = PusherConfig::new(Vec::new());
    cfg.ws_url_override = Some(ws_url);
    let (tx, mut rx) = mpsc::channel(32);
    let (cmd_tx, mut cmd_rx) = mpsc::channel(8);
    let client_task = tokio::spawn(async move { run_session(&api, &cfg, &tx, &mut cmd_rx).await });

    assert!(
        wait_for_event(&mut rx, |ev| matches!(
            ev,
            RealtimeEvent::Typing { channel_id, parent_id, user_id: uid }
                if *channel_id == ch && *parent_id == Some(root_id) && *uid == peer_id
        ))
        .await?
    );

    let watch = RealtimeCommand::WatchChannel {
        subdomain: Subdomain::parse("acme")?,
        channel_id: ch,
    };
    cmd_tx.send(watch).await?;
    for parent_id in [None, Some(root_id)] {
        cmd_tx
            .send(RealtimeCommand::SendTyping {
                channel_id: ch,
                parent_id,
                user_id,
            })
            .await?;
    }

    let frames = collect_frames_until(&mut frames_rx, &root_id.to_string()).await;
    let typing: Vec<_> = frames
        .iter()
        .filter(|f| f.contains("user_typing"))
        .collect();
    assert_eq!(typing.len(), 2);
    assert!(typing[0].contains("\"seq\":1") && typing[0].contains("\"parent_id\":\"\""));
    assert!(typing[1].contains("\"seq\":2") && typing[1].contains(&root_id.to_string()));

    drop(rx);
    let _ = timeout(Duration::from_secs(2), client_task).await;
    server_task.abort();
    Ok(())
}

async fn spawn_voice_recording_ws_server(
    ch: Uuid,
    root_id: Uuid,
    user_a: Uuid,
    user_b: Uuid,
) -> Result<(Url, tokio::task::JoinHandle<()>), Box<dyn std::error::Error>> {
    let ws_listener = TcpListener::bind("127.0.0.1:0").await?;
    let ws_addr = ws_listener.local_addr()?;
    let handle = tokio::spawn(async move {
        if let Ok((stream, _)) = ws_listener.accept().await
            && let Ok(mut ws) = accept_async(stream).await
        {
            let frames = [
                r#"{"event":"pusher:connection_established","data":"{\"socket_id\":\"8.8\",\"activity_timeout\":60}"}"#.to_owned(),
                r#"{"event":"client-user_recording","channel":"presence-channel.bad","data":{"broken":true}}"#.to_owned(),
                format!(
                    r#"{{"event":"client-user_recording","channel":"presence-channel.{ch}","data":{{"channel_id":"{ch}","user_id":"{user_a}"}}}}"#
                ),
                format!(
                    r#"{{"event":"client-user_recording","channel":"presence-channel.{ch}","data":{{"action":"client-user_recording","seq":1,"data":{{"channel_id":"{ch}","parent_id":"{root_id}","user_id":"{user_b}"}}}}}}"#
                ),
            ];
            for frame in frames {
                let _ = ws.send(Message::Text(frame.into())).await;
            }
            let _ = ws.next().await;
        }
    });
    Ok((Url::parse(&format!("ws://{ws_addr}"))?, handle))
}

#[tokio::test]
async fn client_user_recording_decodes_wrapped_flat_thread_and_ignores_malformed()
-> Result<(), Box<dyn std::error::Error>> {
    let (ch, root_id, user_a, user_b) = (
        Uuid::from_u128(0x80),
        Uuid::from_u128(0x81),
        Uuid::from_u128(0x82),
        Uuid::from_u128(0x83),
    );
    let (ws_url, server_task) =
        spawn_voice_recording_ws_server(ch, root_id, user_a, user_b).await?;
    let api = make_api_client(spawn_auth_server()?)?;
    let mut cfg = PusherConfig::new(Vec::new());
    cfg.ws_url_override = Some(ws_url);
    let (tx, mut rx) = mpsc::channel(16);
    let (_cmd_tx, mut cmd_rx) = mpsc::channel(4);
    let client_task = tokio::spawn(async move { run_session(&api, &cfg, &tx, &mut cmd_rx).await });

    let received = timeout(Duration::from_secs(2), async {
        let mut events = Vec::new();
        while let Some(ev) = rx.recv().await {
            if let RealtimeEvent::Recording {
                channel_id,
                parent_id,
                user_id,
            } = ev
            {
                events.push((channel_id, parent_id, user_id));
                if events.len() == 2 {
                    break;
                }
            }
        }
        events
    })
    .await?;

    assert_eq!(
        received,
        vec![(ch, None, user_a), (ch, Some(root_id), user_b)]
    );

    drop(rx);
    let _ = timeout(Duration::from_secs(2), client_task).await;
    server_task.abort();
    Ok(())
}
