//! Jitsi Videobridge (JVB) Colibri WebSocket bridge-channel client (`<web-socket url="wss://..."/>`).
//!
//! Modern JVB deployments advertise a Colibri WebSocket URL inside the Jingle `<transport>` instead
//! of (or alongside) an SCTP `DataChannel`, and require `ReceiverVideoConstraints` over this channel
//! before forwarding remote video RTP streams.

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tracing::{debug, info, warn};

use crate::{
    colibri::{
        ColibriEvent, VideoConstraints, encode_receiver_video_constraints, parse_colibri_message,
    },
    types::VoiceEvent,
};

const CMD_CAPACITY: usize = 16;

/// Handle to a background Colibri WebSocket bridge-channel task (shuts down cleanly on drop).
pub(crate) struct ColibriWsHandle {
    cmd_tx: mpsc::Sender<VideoConstraints>,
}

impl ColibriWsHandle {
    /// Spawns a Colibri WebSocket task if `url` is a valid `wss://` (or loopback `ws://`) URL.
    pub(crate) fn spawn(
        url: String,
        initial_constraints: VideoConstraints,
        event_tx: mpsc::Sender<VoiceEvent>,
    ) -> Option<Self> {
        if !kerm_meet_rt::is_allowed_colibri_ws_url(&url) {
            warn!("ignoring disallowed Colibri WebSocket URL");
            return None;
        }
        let (cmd_tx, cmd_rx) = mpsc::channel(CMD_CAPACITY);
        tokio::spawn(run_colibri_ws(url, initial_constraints, cmd_rx, event_tx));
        Some(Self { cmd_tx })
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
    initial_constraints: VideoConstraints,
    mut cmd_rx: mpsc::Receiver<VideoConstraints>,
    event_tx: mpsc::Sender<VoiceEvent>,
) {
    kerm_meet_rt::ensure_rustls_provider();

    let Ok((mut ws, _)) = connect_async(&url)
        .await
        .inspect_err(|err| warn!(error = %err, "Colibri WebSocket connect failed"))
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

async fn pump_colibri_ws(
    ws: &mut ColibriWs,
    cmd_rx: &mut mpsc::Receiver<VideoConstraints>,
    event_tx: &mpsc::Sender<VoiceEvent>,
) {
    loop {
        tokio::select! {
            maybe_constraints = cmd_rx.recv() => {
                if !send_updated_constraints(ws, maybe_constraints).await {
                    return;
                }
            }
            maybe_msg = ws.next() => {
                if !handle_inbound_ws_msg(ws, maybe_msg, event_tx).await {
                    return;
                }
            }
        }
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
    use tokio::sync::mpsc;

    use super::ColibriWsHandle;
    use crate::colibri::VideoConstraints;

    #[test]
    fn spawn_rejects_disallowed_colibri_urls() {
        let (event_tx, _event_rx) = mpsc::channel(4);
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
}
