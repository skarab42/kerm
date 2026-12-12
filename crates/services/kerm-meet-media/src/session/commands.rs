//! Voice command dispatch, UDP/TURN packet send, and VU-meter publish helpers for [`crate::session`].

use std::{net::SocketAddr, time::Instant};

use tokio::sync::mpsc;
use tracing::{debug, warn};

use super::{LoopCtx, emit_voice_event};
use crate::{
    audio::AudioPipeline,
    types::{AudioLevelSnapshot, VoiceCommand, VoiceEvent},
    webrtc::VoicePeer,
};

const VU_TICKS_PER_PUBLISH: u8 = 4;

pub(super) async fn on_audio_tick(
    ctx: &mut LoopCtx<'_>,
    tick_count: &mut u8,
    last_levels: &mut AudioLevelSnapshot,
) {
    poll_audio_device_status(ctx).await;
    if let Some(mixed) = ctx.mixer.pop_mixed_frame() {
        ctx.audio.push_playback_samples(&mixed);
    }
    if ctx.mixer.has_backlog()
        && let Some(mixed) = ctx.mixer.pop_mixed_frame()
    {
        ctx.audio.push_playback_samples(&mixed);
    }
    while let Some(frame) = ctx.audio.pop_capture_frame() {
        ctx.peer.send_pcm_frame(&frame, Instant::now());
    }
    *tick_count = tick_count.wrapping_add(1);
    if (*tick_count).is_multiple_of(VU_TICKS_PER_PUBLISH) {
        if let Some(relay) = ctx.turn_relay.as_mut()
            && !relay.poll_timers()
        {
            ctx.turn_relay = None;
        }
        publish_levels_if_changed(ctx.peer, last_levels, ctx.event_tx).await;
    }
}

async fn poll_audio_device_status(ctx: &mut LoopCtx<'_>) {
    if let Some(status) = ctx.audio.poll_status_change() {
        if !status.has_input() {
            ctx.peer.set_muted(true);
        }
        let _ = emit_voice_event(ctx.event_tx, VoiceEvent::DeviceStatusChanged(status)).await;
    }
}

pub(super) async fn send_peer_packet(
    ctx: &mut LoopCtx<'_>,
    relay_addr: Option<SocketAddr>,
    source: SocketAddr,
    destination: SocketAddr,
    contents: &[u8],
) {
    if relay_addr == Some(source)
        && let Some(relay) = ctx.turn_relay.as_mut()
    {
        if let Err(err) = relay.send_to_peer(destination, contents) {
            warn!(error = %err, "TURN relay send failed; falling back to direct UDP");
            ctx.turn_relay = None;
        }
    } else if let Err(err) = ctx.udp.send_to(contents, destination).await {
        debug!(error = %err, %destination, "UDP socket send failed");
    }
}

pub(super) async fn handle_voice_command(
    maybe_cmd: Option<VoiceCommand>,
    ctx: &mut LoopCtx<'_>,
) -> bool {
    match maybe_cmd {
        Some(VoiceCommand::Stop) | None => false,
        Some(VoiceCommand::SetMuted(muted)) => {
            ctx.peer.set_muted(muted);
            true
        }
        Some(VoiceCommand::SetVideoMuted(muted)) => {
            let status = ctx.camera_tx.set_muted(muted);
            ctx.peer.set_video_muted(!ctx.camera_tx.is_active());
            if let Some(status) = status {
                return emit_voice_event(ctx.event_tx, VoiceEvent::CameraStatusChanged(status))
                    .await;
            }
            true
        }
        Some(VoiceCommand::SelectDevices { input, output }) => {
            *ctx.audio = AudioPipeline::open(input.as_deref(), output.as_deref());
            emit_voice_event(
                ctx.event_tx,
                VoiceEvent::DeviceStatusChanged(ctx.audio.status().clone()),
            )
            .await
        }
        Some(VoiceCommand::SelectCamera(device)) => {
            ctx.camera_tx.select_camera(device);
            ctx.peer.set_video_muted(!ctx.camera_tx.is_active());
            true
        }
        Some(VoiceCommand::SourcesAdded(update)) => {
            ctx.peer.apply_sources_added(&update);
            true
        }
        Some(VoiceCommand::SourcesRemoved(update)) => {
            for src in update.video_sources() {
                ctx.video_worker.remove_ssrc(src.ssrc);
            }
            ctx.peer.apply_sources_removed(&update);
            true
        }
        Some(VoiceCommand::SetVideoConstraints(constraints)) => {
            if let Some(ws) = ctx.colibri_ws.as_ref() {
                ws.update_constraints(constraints.clone());
            }
            ctx.peer.set_video_constraints(constraints);
            true
        }
    }
}

async fn publish_levels_if_changed(
    peer: &mut VoicePeer,
    last: &mut AudioLevelSnapshot,
    event_tx: &mpsc::Sender<VoiceEvent>,
) {
    let snap = peer.snapshot_levels_and_decay();
    if levels_differ(&snap, last) {
        *last = snap.clone();
        let _ = emit_voice_event(event_tx, VoiceEvent::LevelsUpdated(snap)).await;
    }
}

fn levels_differ(a: &AudioLevelSnapshot, b: &AudioLevelSnapshot) -> bool {
    (a.local_level - b.local_level).abs() > 0.03
        || a.remote_levels.len() != b.remote_levels.len()
        || a.remote_levels.iter().any(|(k, &v)| {
            b.remote_levels
                .get(k)
                .is_none_or(|&bv| (v - bv).abs() > 0.03)
        })
}
