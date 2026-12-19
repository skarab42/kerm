//! End-to-end integration tests verifying real `kerm-meet-rt` sessions against `kerm-meet-demo`.

use std::time::Duration;

use color_eyre::{Result, eyre::eyre};
use kerm_meet_demo::{MeetDemoConfig, MeetDemoServer};
use kerm_meet_rt::{
    ConnectionState, DisplayName, MeetCommand, MeetEvent, MeetSessionConfig, Participant,
    RoomMessage, RoomName, run_session,
};
use tokio::{sync::mpsc, task::JoinHandle, time::timeout};

const TEST_TIMEOUT: Duration = Duration::from_secs(5);

struct LiveClient {
    endpoint_id: String,
    cmd_tx: mpsc::Sender<MeetCommand>,
    event_rx: mpsc::Receiver<MeetEvent>,
    task: JoinHandle<()>,
}

fn spawn_client(ws_base: &str, room: &str, nick: &str, jwt: Option<&str>) -> Result<LiveClient> {
    let mut cfg = MeetSessionConfig::production(RoomName::parse(room)?, DisplayName::parse(nick)?);
    ws_base.clone_into(&mut cfg.ws_base);
    cfg.jwt = jwt.map(str::to_owned);
    let endpoint_id = cfg.endpoint_id.as_str().to_owned();
    let (event_tx, event_rx) = mpsc::channel(64);
    let (cmd_tx, cmd_rx) = mpsc::channel(32);
    let task = tokio::spawn(run_session(cfg, event_tx, cmd_rx));
    Ok(LiveClient {
        endpoint_id,
        cmd_tx,
        event_rx,
        task,
    })
}

async fn next_event(rx: &mut mpsc::Receiver<MeetEvent>) -> Result<MeetEvent> {
    timeout(TEST_TIMEOUT, rx.recv())
        .await
        .map_err(|_| eyre!("timed out waiting for MeetEvent"))?
        .ok_or_else(|| eyre!("MeetEvent channel closed unexpectedly"))
}

async fn wait_until<F>(rx: &mut mpsc::Receiver<MeetEvent>, mut predicate: F) -> Result<MeetEvent>
where
    F: FnMut(&MeetEvent) -> bool,
{
    timeout(TEST_TIMEOUT, async {
        loop {
            let Some(ev) = rx.recv().await else {
                return Err(eyre!("MeetEvent channel closed before expected event"));
            };
            if predicate(&ev) {
                return Ok(ev);
            }
        }
    })
    .await
    .map_err(|_| eyre!("timed out waiting for matching MeetEvent"))?
}

async fn wait_connected(rx: &mut mpsc::Receiver<MeetEvent>) -> Result<()> {
    let _ = wait_until(rx, |ev| {
        matches!(ev, MeetEvent::ConnectionChanged(ConnectionState::Connected))
    })
    .await?;
    Ok(())
}

async fn disconnect_client(mut client: LiveClient) -> Result<()> {
    client.cmd_tx.send(MeetCommand::Disconnect).await?;
    let _ = wait_until(&mut client.event_rx, |ev| {
        matches!(
            ev,
            MeetEvent::ConnectionChanged(ConnectionState::Disconnected)
        )
    })
    .await?;
    client.task.await?;
    Ok(())
}

async fn collect_seeded_join(
    rx: &mut mpsc::Receiver<MeetEvent>,
) -> Result<(Vec<Participant>, Vec<RoomMessage>)> {
    let mut peers = Vec::new();
    let mut messages = Vec::new();
    let mut connected = false;
    while !connected || messages.is_empty() {
        match next_event(rx).await? {
            MeetEvent::ConnectionChanged(ConnectionState::Connected) => connected = true,
            MeetEvent::ParticipantUpserted(p) => peers.push(p),
            MeetEvent::MessageReceived(m) => messages.push(m),
            _ => {}
        }
    }
    Ok((peers, messages))
}

#[tokio::test]
async fn single_client_joins_room_with_seeded_peers_and_chat() -> Result<()> {
    let server = MeetDemoServer::start(MeetDemoConfig::default()).await?;
    let ws_url = server.endpoints().ws_url.to_string();
    let mut client = spawn_client(
        &ws_url,
        "standup-demo",
        "Alex",
        Some("eyJhbGciOiJIUzI1NiJ9.demo-loopback.sig"),
    )?;

    let (peers, messages) = collect_seeded_join(&mut client.event_rx).await?;
    assert!(
        peers
            .iter()
            .any(|p| p.nick == "Bob" && !p.media.audio_muted && !p.media.video_muted)
    );
    assert!(
        peers
            .iter()
            .any(|p| p.nick == "Charlie" && p.media.audio_muted)
    );
    assert!(messages.iter().any(|m| m.sender_nick == "Bob"));

    client
        .cmd_tx
        .send(MeetCommand::SetAudioMuted(false))
        .await?;
    client.cmd_tx.send(MeetCommand::SetRaisedHand(true)).await?;
    let _ = wait_until(&mut client.event_rx, |ev| {
        matches!(
            ev,
            MeetEvent::ParticipantUpserted(p)
                if p.is_self && !p.media.audio_muted && p.media.raised_hand
        )
    })
    .await?;

    client
        .cmd_tx
        .send(MeetCommand::SendChat("Hello seeded room!".to_owned()))
        .await?;
    let _ = wait_until(&mut client.event_rx, |ev| {
        matches!(
            ev,
            MeetEvent::MessageReceived(m) if m.is_self && m.body == "Hello seeded room!"
        )
    })
    .await?;

    disconnect_client(client).await?;
    server.shutdown().await;
    Ok(())
}

async fn verify_peer_chat_and_media(
    sender: &LiveClient,
    receiver: &mut LiveClient,
    sender_id: &str,
    sender_nick: &str,
) -> Result<()> {
    let chat_text = "Hello Alex from split-screen!";
    sender
        .cmd_tx
        .send(MeetCommand::SendChat(chat_text.to_owned()))
        .await?;
    let _ = wait_until(&mut receiver.event_rx, |ev| {
        matches!(
            ev,
            MeetEvent::MessageReceived(m)
                if !m.is_self && m.sender_nick == sender_nick && m.body == chat_text
        )
    })
    .await?;

    sender
        .cmd_tx
        .send(MeetCommand::SetAudioMuted(false))
        .await?;
    sender.cmd_tx.send(MeetCommand::SetRaisedHand(true)).await?;
    let _ = wait_until(&mut receiver.event_rx, |ev| {
        matches!(
            ev,
            MeetEvent::ParticipantUpserted(p)
                if p.endpoint_id == sender_id && !p.media.audio_muted && p.media.raised_hand
        )
    })
    .await?;
    Ok(())
}

#[tokio::test]
async fn two_real_clients_share_room_presence_and_live_chat() -> Result<()> {
    let server = MeetDemoServer::start(MeetDemoConfig {
        ws_port: 0,
        seed_peers: false,
    })
    .await?;
    let ws_url = server.endpoints().ws_url.to_string();

    let mut alex = spawn_client(&ws_url, "acme-dev", "Alex", None)?;
    wait_connected(&mut alex.event_rx).await?;
    let mut alice = spawn_client(&ws_url, "acme-dev", "Alice", None)?;
    wait_connected(&mut alice.event_rx).await?;

    let alice_id = alice.endpoint_id.clone();
    let _ = wait_until(&mut alex.event_rx, |ev| {
        matches!(
            ev,
            MeetEvent::ParticipantUpserted(p)
                if p.endpoint_id == alice_id && p.nick == "Alice" && !p.is_self
        )
    })
    .await?;

    verify_peer_chat_and_media(&alice, &mut alex, &alice_id, "Alice").await?;

    disconnect_client(alice).await?;
    let _ = wait_until(
        &mut alex.event_rx,
        |ev| matches!(ev, MeetEvent::ParticipantLeft { endpoint_id } if endpoint_id == &alice_id),
    )
    .await?;

    disconnect_client(alex).await?;
    server.shutdown().await;
    Ok(())
}
