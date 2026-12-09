//! Async voice session runner connecting `VoicePeer`, UDP socket, optional `TurnRelay`, and `AudioPipeline`.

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

use self::net::{NetPacket, bind_local_udp, handle_turn_result, recv_net_packet};
use crate::{
    audio::AudioPipeline,
    codec::PlaybackMixer,
    colibri_ws::ColibriWsHandle,
    error::MeetMediaError,
    turn::TurnRelay,
    types::{AudioLevelSnapshot, VoiceCommand, VoiceEvent, VoiceSessionConfig, VoiceState},
    video::worker::VideoDecodeWorker,
    webrtc::{PeerOutput, VoicePeer, bounded_wait},
};

const AUDIO_TICK_MS: u64 = 20;
const VU_TICKS_PER_PUBLISH: u8 = 4;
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

async fn emit_voice_event(event_tx: &mpsc::Sender<VoiceEvent>, event: VoiceEvent) -> bool {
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

    let mut audio = AudioPipeline::open(
        config.input_device.as_deref(),
        config.output_device.as_deref(),
    );
    let status = audio.status().clone();
    if !emit_voice_event(event_tx, VoiceEvent::DeviceStatusChanged(status)).await {
        return Ok(());
    }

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
        audio: &mut audio,
        mixer: PlaybackMixer::default(),
        video_worker: VideoDecodeWorker::spawn(event_tx.clone()),
        colibri_ws,
        event_tx,
    };
    pump_voice_loop(&mut ctx, cmd_rx).await;

    peer.disconnect();
    Ok(())
}

fn spawn_colibri_ws(
    config: &VoiceSessionConfig,
    event_tx: &mpsc::Sender<VoiceEvent>,
) -> Option<ColibriWsHandle> {
    config.offer.colibri_ws_url().and_then(|url| {
        ColibriWsHandle::spawn(
            url.to_owned(),
            config.initial_video_constraints.clone(),
            event_tx.clone(),
        )
    })
}

async fn connect_turn_or_direct(extdisco: &[kerm_meet_rt::ExtDiscoService]) -> Option<TurnRelay> {
    match TurnRelay::connect_from_extdisco(extdisco).await {
        Ok(relay) => relay,
        Err(err) => {
            warn!(error = %err, "TURN relay allocation failed; continuing with direct ICE-UDP");
            None
        }
    }
}

struct LoopCtx<'a> {
    udp: &'a UdpSocket,
    local_addr: SocketAddr,
    turn_relay: Option<TurnRelay>,
    peer: &'a mut VoicePeer,
    audio: &'a mut AudioPipeline,
    mixer: PlaybackMixer,
    video_worker: VideoDecodeWorker,
    colibri_ws: Option<ColibriWsHandle>,
    event_tx: &'a mpsc::Sender<VoiceEvent>,
}

async fn pump_voice_loop(ctx: &mut LoopCtx<'_>, cmd_rx: &mut mpsc::Receiver<VoiceCommand>) {
    let mut udp_buf = vec![0_u8; UDP_BUF_BYTES];
    let mut tick = interval(Duration::from_millis(AUDIO_TICK_MS));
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
    let event = tokio::select! {
        biased;
        () = ctx.event_tx.closed() => StepEvent::Closed,
        maybe_cmd = cmd_rx.recv() => StepEvent::Cmd(maybe_cmd),
        pkt = recv_net_packet(ctx.udp, udp_buf, &mut ctx.turn_relay) => StepEvent::Net(pkt),
        _ = tick.tick() => StepEvent::Tick,
        () = sleep(wait) => StepEvent::Timeout,
    };
    handle_step_event(event, ctx, udp_buf, tick_count, last_levels).await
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
            handle_turn_result(res, &mut ctx.turn_relay, ctx.peer).await;
            true
        }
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

async fn on_audio_tick(
    ctx: &mut LoopCtx<'_>,
    tick_count: &mut u8,
    last_levels: &mut AudioLevelSnapshot,
) {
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
            && !relay.poll_timers().await
        {
            ctx.turn_relay = None;
        }
        publish_levels_if_changed(ctx.peer, last_levels, ctx.event_tx).await;
    }
}

fn flush_video_pli_requests(ctx: &mut LoopCtx<'_>) {
    let now = Instant::now();
    while let Some(ssrc) = ctx.video_worker.try_recv_pli() {
        ctx.peer.request_video_keyframe(ssrc, now);
    }
}

async fn drain_peer_outputs(ctx: &mut LoopCtx<'_>) -> Instant {
    flush_video_pli_requests(ctx);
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
            PeerOutput::Timeout(at) => return at,
        }
    }
    Instant::now() + MAX_RTC_SLEEP
}

async fn send_peer_packet(
    ctx: &mut LoopCtx<'_>,
    relay_addr: Option<SocketAddr>,
    source: SocketAddr,
    destination: SocketAddr,
    contents: &[u8],
) {
    if relay_addr == Some(source)
        && let Some(relay) = ctx.turn_relay.as_mut()
    {
        if let Err(err) = relay.send_to_peer(destination, contents).await {
            debug!(error = %err, "TURN relay send failed");
        }
    } else if let Err(err) = ctx.udp.send_to(contents, destination).await {
        debug!(error = %err, %destination, "UDP socket send failed");
    }
}

async fn handle_voice_command(maybe_cmd: Option<VoiceCommand>, ctx: &mut LoopCtx<'_>) -> bool {
    match maybe_cmd {
        Some(VoiceCommand::Stop) | None => false,
        Some(VoiceCommand::SetMuted(muted)) => {
            ctx.peer.set_muted(muted);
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
