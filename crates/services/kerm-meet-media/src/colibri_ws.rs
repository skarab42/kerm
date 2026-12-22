//! Jitsi Videobridge (JVB) Colibri WebSocket bridge-channel client (`<web-socket url="wss://..."/>`).
//!
//! Modern JVB deployments advertise a Colibri WebSocket URL inside the Jingle `<transport>` instead
//! of (or alongside) an SCTP `DataChannel`, and require `ReceiverVideoConstraints` over this channel
//! before forwarding remote video RTP streams.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::{sync::mpsc, task::AbortHandle};
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tracing::{debug, info, warn};

use crate::{
    colibri::{
        ColibriEvent, VideoConstraints, encode_receiver_video_constraints, parse_colibri_message,
    },
    types::VoiceEvent,
};

const CMD_CAPACITY: usize = 16;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Handle to a background Colibri WebSocket bridge-channel task (aborts/shuts down cleanly on drop).
pub(crate) struct ColibriWsHandle {
    cmd_tx: mpsc::Sender<VideoConstraints>,
    task: AbortHandle,
}

impl Drop for ColibriWsHandle {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl ColibriWsHandle {
    /// Spawns a Colibri WebSocket task if `url` is a valid `wss://` URL.
    pub(crate) fn spawn(
        url: String,
        initial_constraints: VideoConstraints,
        event_tx: mpsc::Sender<VoiceEvent>,
    ) -> Option<Self> {
        if !kerm_meet_rt::is_allowed_colibri_ws_url(&url) {
            warn!("ignoring disallowed Colibri WebSocket URL");
            return None;
        }
        Some(Self::spawn_unchecked(url, initial_constraints, event_tx))
    }

    fn spawn_unchecked(
        url: String,
        initial_constraints: VideoConstraints,
        event_tx: mpsc::Sender<VoiceEvent>,
    ) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel(CMD_CAPACITY);
        let task =
            tokio::spawn(run_colibri_ws(url, initial_constraints, cmd_rx, event_tx)).abort_handle();
        Self { cmd_tx, task }
    }

    /// Sends updated receiver video constraints to JVB without blocking the audio loop.
    pub(crate) fn update_constraints(&self, constraints: VideoConstraints) {
        if let Err(err) = self.cmd_tx.try_send(constraints) {
            warn!(error = %err, "failed to enqueue Colibri video constraints");
        }
    }
}

type ColibriWs =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn run_colibri_ws(
    url: String,
    mut initial_constraints: VideoConstraints,
    mut cmd_rx: mpsc::Receiver<VideoConstraints>,
    event_tx: mpsc::Sender<VoiceEvent>,
) {
    kerm_core::ensure_rustls_provider();

    let Some(mut ws) =
        connect_colibri_ws(&url, &mut initial_constraints, &mut cmd_rx, &event_tx).await
    else {
        return;
    };
    info!("Colibri WebSocket bridge channel connected");

    let initial_payload = encode_receiver_video_constraints(&initial_constraints);
    if let Err(err) = ws.send(Message::Text(initial_payload.into())).await {
        warn!(error = %err, "Colibri WebSocket initial constraints send failed");
        return;
    }
    pump_colibri_ws(&mut ws, &mut cmd_rx, &event_tx).await;
}

async fn connect_colibri_ws(
    url: &str,
    initial_constraints: &mut VideoConstraints,
    cmd_rx: &mut mpsc::Receiver<VideoConstraints>,
    event_tx: &mpsc::Sender<VoiceEvent>,
) -> Option<ColibriWs> {
    let connect_fut = tokio::time::timeout(CONNECT_TIMEOUT, connect_async(url));
    tokio::pin!(connect_fut);
    loop {
        tokio::select! {
            biased;
            () = event_tx.closed() => {
                debug!("voice event receiver closed during Colibri WebSocket connect");
                return None;
            }
            maybe_cmd = cmd_rx.recv() => {
                let Some(updated) = maybe_cmd else {
                    debug!("Colibri WebSocket handle dropped during connect");
                    return None;
                };
                *initial_constraints = updated;
            }
            res = &mut connect_fut => {
                return match res {
                    Ok(Ok((ws, _))) => Some(ws),
                    Ok(Err(err)) => {
                        warn!(error = %err, "Colibri WebSocket connect failed");
                        None
                    }
                    Err(_) => {
                        warn!("Colibri WebSocket connect timed out");
                        None
                    }
                };
            }
        }
    }
}

async fn pump_colibri_ws(
    ws: &mut ColibriWs,
    cmd_rx: &mut mpsc::Receiver<VideoConstraints>,
    event_tx: &mpsc::Sender<VoiceEvent>,
) {
    loop {
        let keep_going = tokio::select! {
            biased;
            () = event_tx.closed() => {
                close_colibri_ws(ws).await;
                false
            }
            maybe_constraints = cmd_rx.recv() => {
                send_updated_constraints(ws, maybe_constraints).await
            }
            maybe_msg = ws.next() => handle_inbound_ws_msg(ws, maybe_msg, event_tx).await,
        };
        if !keep_going {
            return;
        }
    }
}

async fn close_colibri_ws(ws: &mut ColibriWs) {
    if let Err(err) = ws.close(None).await {
        debug!(error = %err, "Colibri WebSocket close failed");
    }
}

async fn send_updated_constraints(
    ws: &mut ColibriWs,
    maybe_constraints: Option<VideoConstraints>,
) -> bool {
    let Some(constraints) = maybe_constraints else {
        if let Err(err) = ws.close(None).await {
            debug!(error = %err, "Colibri WebSocket close failed");
        }
        return false;
    };
    let payload = encode_receiver_video_constraints(&constraints);
    if let Err(err) = ws.send(Message::Text(payload.into())).await {
        debug!(error = %err, "Colibri WebSocket send failed");
        return false;
    }
    true
}

async fn handle_inbound_ws_msg(
    ws: &mut ColibriWs,
    maybe_msg: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>,
    event_tx: &mpsc::Sender<VoiceEvent>,
) -> bool {
    match maybe_msg {
        Some(Ok(Message::Text(text))) => {
            if let Some(ColibriEvent::DominantSpeakerChanged { endpoint_id, .. }) =
                parse_colibri_message(text.as_bytes())
                && let Err(err) = event_tx.try_send(VoiceEvent::DominantSpeakerChanged(endpoint_id))
            {
                debug!(error = %err, "dropped Colibri dominant-speaker event");
            }
            true
        }
        Some(Ok(Message::Ping(payload))) => {
            if let Err(err) = ws.send(Message::Pong(payload)).await {
                warn!(error = %err, "Colibri WebSocket Pong send failed");
                return false;
            }
            true
        }
        Some(Err(err)) => {
            warn!(error = %err, "Colibri WebSocket stream failed");
            false
        }
        Some(Ok(Message::Close(_))) | None => false,
        Some(Ok(_)) => true,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use futures_util::{SinkExt, StreamExt};
    use tokio::{
        net::TcpListener,
        sync::{mpsc, oneshot},
        time::timeout,
    };
    use tokio_tungstenite::{accept_async, tungstenite::Message};

    use super::ColibriWsHandle;
    use crate::{colibri::VideoConstraints, types::VoiceEvent};

    #[test]
    fn spawn_rejects_disallowed_colibri_urls() {
        let (event_tx, _event_rx) = mpsc::channel(4);
        assert!(
            ColibriWsHandle::spawn(
                "ws://127.0.0.1:9222/colibri-ws".to_owned(),
                VideoConstraints::default(),
                event_tx.clone(),
            )
            .is_none()
        );
        assert!(
            ColibriWsHandle::spawn(
                "ws://localhost:80@evil.example/colibri-ws".to_owned(),
                VideoConstraints::default(),
                event_tx.clone(),
            )
            .is_none()
        );
        assert!(
            ColibriWsHandle::spawn(
                "https://kmeet.infomaniak.com/colibri-ws".to_owned(),
                VideoConstraints::default(),
                event_tx,
            )
            .is_none()
        );
    }

    #[tokio::test]
    async fn drop_during_hanging_handshake_cancels_promptly()
    -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let (accepted_tx, accepted_rx) = oneshot::channel();
        let server = tokio::spawn(async move {
            if let Ok((_stream, _)) = listener.accept().await {
                if accepted_tx.send(()).is_err() {
                    return;
                }
                // Hold the TCP socket open without completing the WS upgrade.
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        });

        let (event_tx, mut event_rx) = mpsc::channel(4);
        let handle = ColibriWsHandle::spawn_unchecked(
            format!("ws://{addr}/colibri-ws"),
            VideoConstraints::default(),
            event_tx,
        );

        // Wait until the TCP connection is accepted (hanging in WS upgrade), then drop handle.
        timeout(Duration::from_secs(1), accepted_rx).await??;
        drop(handle);

        let closed = timeout(Duration::from_millis(200), event_rx.recv()).await?;
        assert!(
            closed.is_none(),
            "Colibri task must exit and drop event_tx promptly after handle drop"
        );
        server.abort();
        Ok(())
    }

    fn spawn_mock_jvb_server(
        listener: TcpListener,
        initial_tx: oneshot::Sender<String>,
        updated_tx: oneshot::Sender<String>,
    ) -> tokio::task::JoinHandle<Result<(), String>> {
        tokio::spawn(async move {
            let (stream, _) = listener
                .accept()
                .await
                .map_err(|err| format!("accept failed: {err}"))?;
            let mut ws = accept_async(stream)
                .await
                .map_err(|err| format!("ws upgrade failed: {err}"))?;

            let Some(Ok(Message::Text(initial))) = ws.next().await else {
                return Err("missing initial constraints frame".to_owned());
            };
            drop(initial_tx.send(initial.to_string()));

            let Some(Ok(Message::Text(updated))) = ws.next().await else {
                return Err("missing updated constraints frame".to_owned());
            };
            drop(updated_tx.send(updated.to_string()));

            ws.send(Message::Ping(b"jvb-ping".to_vec().into()))
                .await
                .map_err(|err| format!("ping send failed: {err}"))?;
            let Some(Ok(Message::Pong(pong))) = ws.next().await else {
                return Err("missing Pong reply".to_owned());
            };
            if pong.as_ref() != b"jvb-ping" {
                return Err(format!("unexpected pong payload: {pong:?}"));
            }

            let speaker_json = r#"{"colibriClass":"DominantSpeakerEndpointChangeEvent","dominantSpeakerEndpoint":"ep42","previousSpeakers":[]}"#;
            ws.send(Message::Text(speaker_json.into()))
                .await
                .map_err(|err| format!("speaker send failed: {err}"))?;

            match ws.next().await {
                Some(Ok(Message::Close(_)) | Err(_)) | None => Ok(()),
                Some(Ok(other)) => Err(format!("unexpected frame after drop: {other:?}")),
            }
        })
    }

    #[tokio::test]
    async fn loopback_ws_exchanges_constraints_pong_speaker_and_disconnects_on_drop()
    -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let (initial_tx, initial_rx) = oneshot::channel();
        let (updated_tx, updated_rx) = oneshot::channel();
        let server = spawn_mock_jvb_server(listener, initial_tx, updated_tx);

        let (event_tx, mut event_rx) = mpsc::channel(8);
        let handle = ColibriWsHandle::spawn_unchecked(
            format!("ws://{addr}/colibri-ws"),
            VideoConstraints::active(180, None),
            event_tx,
        );

        let initial_frame = timeout(Duration::from_secs(2), initial_rx).await??;
        let initial_json: serde_json::Value = serde_json::from_str(&initial_frame)?;
        assert_eq!(initial_json["colibriClass"], "ReceiverVideoConstraints");
        assert_eq!(initial_json["defaultConstraints"]["maxHeight"], 180);

        handle.update_constraints(VideoConstraints::active(360, Some("ep42".to_owned())));
        let updated_frame = timeout(Duration::from_secs(2), updated_rx).await??;
        let updated_json: serde_json::Value = serde_json::from_str(&updated_frame)?;
        assert_eq!(updated_json["colibriClass"], "ReceiverVideoConstraints");
        assert_eq!(updated_json["defaultConstraints"]["maxHeight"], 360);
        assert_eq!(updated_json["onStageSources"][0], "ep42-v0");

        let speaker_ev = timeout(Duration::from_secs(2), event_rx.recv()).await?;
        assert!(
            matches!(speaker_ev, Some(VoiceEvent::DominantSpeakerChanged(ref ep)) if ep == "ep42"),
            "expected DominantSpeakerChanged(\"ep42\"), got {speaker_ev:?}"
        );

        drop(handle);
        timeout(Duration::from_secs(2), server).await???;
        Ok(())
    }
}
