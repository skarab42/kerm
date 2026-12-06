//! Deterministic loopback WebSocket tests for `kchat_realtime::run_session`.

use std::{
    io::{Read, Write},
    net::TcpListener as StdTcpListener,
    thread,
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use kchat_api::{BearerToken, HostResolver, KchatClient, Subdomain};
use kchat_realtime::{
    ConnectionState, EventScope, PusherConfig, RealtimeCommand, RealtimeEvent,
    WorkspaceSubscription, run_session,
};
use tokio::{net::TcpListener, sync::mpsc, time::timeout};
use tokio_tungstenite::{accept_async, tungstenite::Message};
use url::Url;
use uuid::Uuid;

fn spawn_auth_server() -> Result<Url, std::io::Error> {
    let listener = StdTcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;

    thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0_u8; 2048];
            let _ = stream.read(&mut buf);
            let body = r#"{"auth":"kchat-key:sig"}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });

    Url::parse(&format!("http://{addr}")).map_err(std::io::Error::other)
}

fn make_api_client(auth_url: Url) -> Result<KchatClient, Box<dyn std::error::Error>> {
    let token = BearerToken::parse("ik_realtime_test_token")?;
    let resolver = HostResolver::with_overrides(auth_url.clone(), auth_url);
    Ok(KchatClient::with_resolver(&token, resolver)?)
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
