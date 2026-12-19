//! Async voice session runner connecting `VoicePeer`, UDP socket, optional `TurnRelay`, and `AudioPipeline`.

mod audio;
mod camera;
mod commands;
mod net;

use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};

use tokio::{
    net::UdpSocket,
    sync::mpsc,
    time::{interval, sleep},
};
use tracing::{debug, info, warn};

use self::{
    audio::AudioIoState,
    camera::{CameraTxEvent, CameraTxState},
    commands::{apply_audio_device_status, handle_voice_command, on_audio_tick, send_peer_packet},
    net::{
        NetPacket, bind_local_udp, connect_turn_or_direct, handle_turn_result,
        handle_turn_write_result, recv_net_packet, spawn_colibri_ws,
    },
};
use crate::{
    codec::PlaybackMixer,
    colibri_ws::ColibriWsHandle,
    error::MeetMediaError,
    turn::TurnRelay,
    types::{
        AudioDeviceStatus, AudioLevelSnapshot, CameraDeviceStatus, OPUS_FRAME_MS, VoiceCommand,
        VoiceEvent, VoiceSessionConfig, VoiceState,
    },
    video::worker::VideoDecodeWorker,
    webrtc::{PeerOutput, VoicePeer, bounded_wait},
};

const UDP_BUF_BYTES: usize = 2048;
const MAX_RTC_SLEEP: Duration = Duration::from_millis(25);

/// Runs a live bidirectional `WebRTC` Opus audio session until [`VoiceCommand::Stop`] or channel close.
pub async fn run_voice_session(
    config: VoiceSessionConfig,
    event_tx: mpsc::Sender<VoiceEvent>,
    mut cmd_rx: mpsc::Receiver<VoiceCommand>,
) {
    if !emit_voice_event(&event_tx, VoiceEvent::StateChanged(VoiceState::Connecting)).await {
        return;
    }

    if let Err(err) = Box::pin(run_session_inner(config, &event_tx, &mut cmd_rx)).await {
        warn!(error = %err, "kerm-meet-media voice session failed");
        let _ = emit_voice_event(&event_tx, VoiceEvent::Error(err.to_string())).await;
    }

    let _ = emit_voice_event(
        &event_tx,
        VoiceEvent::StateChanged(VoiceState::Disconnected),
    )
    .await;
}

pub(crate) async fn emit_voice_event(
    event_tx: &mpsc::Sender<VoiceEvent>,
    event: VoiceEvent,
) -> bool {
    if event_tx.send(event).await.is_err() {
        debug!("voice event receiver closed");
        return false;
    }
    true
}

async fn run_session_inner(
    config: VoiceSessionConfig,
    event_tx: &mpsc::Sender<VoiceEvent>,
    cmd_rx: &mut mpsc::Receiver<VoiceCommand>,
) -> Result<(), MeetMediaError> {
    let udp = bind_local_udp().await?;
    let local_addr = udp.local_addr()?;

    let turn_relay = connect_turn_or_direct(&config.extdisco).await;
    let relay_addr = turn_relay.as_ref().map(TurnRelay::relayed_addr);

    let (mut peer, answer) = VoicePeer::from_jingle_offer(
        &config.offer,
        local_addr,
        relay_addr,
        config.initial_muted,
        Instant::now(),
    )?;
    peer.set_video_constraints(config.initial_video_constraints.clone());
    let colibri_ws = spawn_colibri_ws(&config, event_tx);
    let mut peer = Box::new(peer);
    if !emit_voice_event(event_tx, VoiceEvent::JingleAnswerReady(answer)).await {
        return Ok(());
    }

    let Some((audio, camera_tx)) = init_local_devices(&config, &mut peer, event_tx).await else {
        return Ok(());
    };

    info!(
        local = %local_addr,
        relayed = relay_addr.is_some(),
        colibri_ws = colibri_ws.is_some(),
        "kerm-meet-media voice session started"
    );

    let mut ctx = LoopCtx {
        udp: &udp,
        local_addr,
        turn_relay,
        peer: &mut peer,
        audio,
        mixer: PlaybackMixer::default(),
        video_worker: VideoDecodeWorker::spawn(event_tx.clone()),
        camera_tx,
        colibri_ws,
        event_tx,
    };
    pump_voice_loop(&mut ctx, cmd_rx).await;
    ctx.camera_tx.stop();

    peer.disconnect();
    Ok(())
}

async fn init_local_devices(
    config: &VoiceSessionConfig,
    peer: &mut VoicePeer,
    event_tx: &mpsc::Sender<VoiceEvent>,
) -> Option<(AudioIoState, CameraTxState)> {
    let audio =
        AudioIoState::open_initial(config.input_device.clone(), config.output_device.clone()).await;
    if let Some(status) = audio.status().cloned()
        && !emit_voice_event(event_tx, VoiceEvent::DeviceStatusChanged(status)).await
    {
        return None;
    }
    let mut camera_tx = CameraTxState::new(config.camera_device.clone());
    if !config.initial_video_muted {
        let _ = camera_tx.set_muted(false);
        peer.set_video_muted(!camera_tx.is_active());
    }
    Some((audio, camera_tx))
}

struct LoopCtx<'a> {
    udp: &'a UdpSocket,
    local_addr: SocketAddr,
    turn_relay: Option<TurnRelay>,
    peer: &'a mut VoicePeer,
    audio: AudioIoState,
    mixer: PlaybackMixer,
    video_worker: VideoDecodeWorker,
    camera_tx: CameraTxState,
    colibri_ws: Option<ColibriWsHandle>,
    event_tx: &'a mpsc::Sender<VoiceEvent>,
}

async fn pump_voice_loop(ctx: &mut LoopCtx<'_>, cmd_rx: &mut mpsc::Receiver<VoiceCommand>) {
    let mut udp_buf = vec![0_u8; UDP_BUF_BYTES];
    let mut tick = interval(Duration::from_millis(u64::from(OPUS_FRAME_MS)));
    let mut tick_count: u8 = 0;
    let mut last_levels = AudioLevelSnapshot::default();

    while pump_voice_step(
        ctx,
        cmd_rx,
        &mut udp_buf,
        (&mut tick, &mut tick_count),
        &mut last_levels,
    )
    .await
    {}
}

enum StepEvent {
    Closed,
    Cmd(Option<VoiceCommand>),
    Net(NetPacket),
    AudioOpened(AudioDeviceStatus),
    Camera(CameraTxEvent),
    Tick,
    Timeout,
}

async fn pump_voice_step(
    ctx: &mut LoopCtx<'_>,
    cmd_rx: &mut mpsc::Receiver<VoiceCommand>,
    udp_buf: &mut [u8],
    tick_state: (&mut tokio::time::Interval, &mut u8),
    last_levels: &mut AudioLevelSnapshot,
) -> bool {
    let (tick, tick_count) = tick_state;
    let next_deadline = drain_peer_outputs(ctx).await;
    let wait = bounded_wait(next_deadline, Instant::now(), MAX_RTC_SLEEP);
    let event = await_step_event(ctx, cmd_rx, udp_buf, tick, wait).await;
    handle_step_event(event, ctx, udp_buf, tick_count, last_levels).await
}

async fn await_step_event(
    ctx: &mut LoopCtx<'_>,
    cmd_rx: &mut mpsc::Receiver<VoiceCommand>,
    udp_buf: &mut [u8],
    tick: &mut tokio::time::Interval,
    wait: Duration,
) -> StepEvent {
    tokio::select! {
        biased;
        () = ctx.event_tx.closed() => StepEvent::Closed,
        maybe_cmd = cmd_rx.recv() => StepEvent::Cmd(maybe_cmd),
        pkt = recv_net_packet(ctx.udp, udp_buf, &mut ctx.turn_relay) => StepEvent::Net(pkt),
        _ = tick.tick() => StepEvent::Tick,
        audio_status = ctx.audio.next_open_completed() => StepEvent::AudioOpened(audio_status),
        cam_ev = ctx.camera_tx.next_event() => StepEvent::Camera(cam_ev),
        () = sleep(wait) => StepEvent::Timeout,
    }
}

async fn handle_step_event(
    event: StepEvent,
    ctx: &mut LoopCtx<'_>,
    udp_buf: &[u8],
    tick_count: &mut u8,
    last_levels: &mut AudioLevelSnapshot,
) -> bool {
    match event {
        StepEvent::Closed => {
            debug!("voice event receiver closed; stopping media loop");
            false
        }
        StepEvent::Cmd(cmd) => handle_voice_command(cmd, ctx).await,
        StepEvent::Net(NetPacket::Udp(Ok((n, src)))) => {
            ctx.peer
                .handle_receive(src, ctx.local_addr, &udp_buf[..n], Instant::now());
            true
        }
        StepEvent::Net(NetPacket::Udp(Err(err))) => {
            debug!(error = %err, "UDP socket receive failed");
            true
        }
        StepEvent::Net(NetPacket::Turn(res)) => {
            handle_turn_result(res, &mut ctx.turn_relay, ctx.peer);
            true
        }
        StepEvent::Net(NetPacket::TurnWrite(res)) => {
            handle_turn_write_result(res, &mut ctx.turn_relay);
            true
        }
        StepEvent::AudioOpened(status) => apply_audio_device_status(ctx, status).await,
        StepEvent::Camera(cam_ev) => handle_camera_event(cam_ev, ctx).await,
        StepEvent::Tick => {
            on_audio_tick(ctx, tick_count, last_levels).await;
            true
        }
        StepEvent::Timeout => {
            ctx.peer.handle_timeout(Instant::now());
            true
        }
    }
}

async fn handle_camera_event(event: CameraTxEvent, ctx: &mut LoopCtx<'_>) -> bool {
    let reason = match event {
        CameraTxEvent::OpenCompleted(status) => {
            ctx.peer.set_video_muted(!ctx.camera_tx.is_active());
            return emit_voice_event(ctx.event_tx, VoiceEvent::CameraStatusChanged(status)).await;
        }
        CameraTxEvent::RawFrame(Some(frame)) => {
            ctx.camera_tx.handle_raw_frame(frame, ctx.event_tx);
            return true;
        }
        CameraTxEvent::EncodedVp8(Some(vp8)) => {
            let sent = ctx.peer.send_vp8_frame(&vp8, Instant::now());
            request_keyframe_if_dropped(sent, &ctx.camera_tx);
            return true;
        }
        CameraTxEvent::RawFrame(None) => "camera stream ended",
        CameraTxEvent::EncodedVp8(None) => {
            warn!("VP8 encode worker exited unexpectedly; disabling local camera");
            "video encoder stopped unexpectedly"
        }
    };
    let status = CameraDeviceStatus::Unavailable {
        reason: reason.to_owned(),
    };
    let _ = ctx.camera_tx.set_muted(true);
    ctx.peer.set_video_muted(true);
    emit_voice_event(ctx.event_tx, VoiceEvent::CameraStatusChanged(status)).await
}

async fn drain_peer_outputs(ctx: &mut LoopCtx<'_>) -> Instant {
    let now = Instant::now();
    for ssrc in ctx.video_worker.drain_plis() {
        ctx.peer.request_video_keyframe(ssrc, now);
    }
    let relay_addr = ctx.turn_relay.as_ref().map(TurnRelay::relayed_addr);
    while let Some(out) = ctx.peer.poll_step() {
        match out {
            PeerOutput::Transmit {
                source,
                destination,
                contents,
            } => send_peer_packet(ctx, relay_addr, source, destination, &contents).await,
            PeerOutput::DecodedAudio { ssrc, pcm } => ctx.mixer.push(ssrc, pcm),
            PeerOutput::StateChanged(state) => {
                request_keyframe_on_connected(state, &ctx.camera_tx);
                let _ = emit_voice_event(ctx.event_tx, VoiceEvent::StateChanged(state)).await;
            }
            PeerOutput::DominantSpeakerChanged(endpoint_id) => {
                let _ = emit_voice_event(
                    ctx.event_tx,
                    VoiceEvent::DominantSpeakerChanged(endpoint_id),
                )
                .await;
            }
            PeerOutput::EncodedVideo(frame) => {
                // Best-effort off-thread VP8 decode so video never stalls the 20 ms audio loop.
                ctx.video_worker.submit(frame);
            }
            PeerOutput::KeyframeRequested => {
                debug!("remote peer requested local video keyframe (RTCP PLI/FIR)");
                ctx.camera_tx.request_keyframe();
            }
            PeerOutput::Timeout(at) => return at,
        }
    }
    Instant::now() + MAX_RTC_SLEEP
}

fn request_keyframe_on_connected(state: VoiceState, camera_tx: &CameraTxState) {
    if matches!(state, VoiceState::Connected { .. }) {
        camera_tx.request_keyframe();
    }
}

fn request_keyframe_if_dropped(sent: bool, camera_tx: &CameraTxState) {
    if !sent && camera_tx.is_active() {
        camera_tx.request_keyframe();
    }
}

#[cfg(test)]
mod tests {
    use super::{CameraTxState, request_keyframe_if_dropped, request_keyframe_on_connected};
    use crate::{
        camera::CameraPipeline, types::VoiceState, video::encode_worker::VideoEncodeWorker,
    };

    fn active_camera_with_cleared_kf() -> CameraTxState {
        let (pipeline, _frame_tx) = CameraPipeline::active_for_test("Test Cam".to_owned());
        CameraTxState::active_for_test(pipeline, VideoEncodeWorker::with_closed_output_for_test())
    }

    #[test]
    fn connected_state_transition_requests_keyframe() {
        let camera_tx = active_camera_with_cleared_kf();
        assert!(!camera_tx.is_keyframe_requested_for_test());

        for non_connected in [
            VoiceState::Idle,
            VoiceState::Connecting,
            VoiceState::Disconnected,
        ] {
            request_keyframe_on_connected(non_connected, &camera_tx);
            assert!(
                !camera_tx.is_keyframe_requested_for_test(),
                "non-connected state {non_connected:?} must not request keyframe"
            );
        }

        request_keyframe_on_connected(VoiceState::Connected { relayed: false }, &camera_tx);
        assert!(
            camera_tx.is_keyframe_requested_for_test(),
            "Connected transition must request a keyframe"
        );
    }

    #[test]
    fn dropped_vp8_frame_requests_keyframe_when_camera_active() {
        let active = active_camera_with_cleared_kf();
        request_keyframe_if_dropped(true, &active);
        assert!(
            !active.is_keyframe_requested_for_test(),
            "successfully sent frame must not request a keyframe"
        );

        request_keyframe_if_dropped(false, &active);
        assert!(
            active.is_keyframe_requested_for_test(),
            "dropped frame while active must re-request a keyframe"
        );

        let inactive = CameraTxState::new(None);
        request_keyframe_if_dropped(false, &inactive);
        assert!(!inactive.is_keyframe_requested_for_test());
    }
}
