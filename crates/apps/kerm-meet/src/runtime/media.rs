//! Voice session and solo local webcam preview lifecycle helpers for `kerm-meet`.

use kerm_meet_media::{CameraDeviceStatus, VoiceCommand, VoiceEvent, VoiceSessionConfig};
use tracing::{info, warn};

use super::{
    RuntimeContext,
    handles::{LocalPreviewHandle, spawn_voice_handle, stop_voice_gracefully},
};
use crate::action::Action;

pub(super) async fn stop_active_voice(ctx: &mut RuntimeContext) {
    if let Some(demo) = ctx.demo_media.take() {
        demo.stop().await;
    }
    stop_local_preview(ctx).await;
    if let Some(voice) = ctx.active_voice.take() {
        stop_voice_gracefully(voice).await;
    }
}

pub(super) async fn stop_local_preview(ctx: &mut RuntimeContext) {
    if let Some(preview) = ctx.local_preview.take() {
        preview.stop().await;
    }
}

async fn start_local_preview(ctx: &mut RuntimeContext, preferred_device: Option<String>) {
    stop_local_preview(ctx).await;
    if ctx.endpoints.is_overridden() {
        info!("host webcam preview disabled in loopback mode");
        return;
    }
    #[cfg(test)]
    if ctx.fake_io {
        ctx.local_preview = Some(LocalPreviewHandle::spawn_fake(
            preferred_device,
            ctx.voice_generation,
            ctx.tx.clone(),
        ));
        return;
    }
    ctx.local_preview = Some(LocalPreviewHandle::spawn(
        preferred_device,
        ctx.voice_generation,
        ctx.tx.clone(),
    ));
}

pub(super) async fn send_voice_cmd(ctx: &mut RuntimeContext, cmd: VoiceCommand) {
    if let Some(voice) = ctx.active_voice.as_ref() {
        if let Err(err) = voice.cmd_tx.try_send(cmd) {
            warn!(error = %err, "failed to enqueue Meet voice command");
        }
        return;
    }
    handle_solo_voice_cmd(ctx, cmd).await;
}

async fn handle_solo_voice_cmd(ctx: &mut RuntimeContext, cmd: VoiceCommand) {
    match cmd {
        VoiceCommand::SetVideoMuted(false) => {
            ctx.video_muted = false;
            start_local_preview(ctx, ctx.config.camera_device.clone()).await;
        }
        VoiceCommand::SetVideoMuted(true) => {
            ctx.video_muted = true;
            stop_local_preview(ctx).await;
            let action = Action::Voice {
                generation: ctx.voice_generation,
                event: VoiceEvent::CameraStatusChanged(CameraDeviceStatus::Idle),
            };
            if let Err(err) = ctx.tx.try_send(action) {
                warn!(error = %err, "failed to forward idle camera status to UI");
            }
        }
        VoiceCommand::SelectCamera(device) => {
            if !ctx.video_muted && ctx.local_preview.is_some() {
                start_local_preview(ctx, device).await;
            } else {
                stop_local_preview(ctx).await;
            }
        }
        VoiceCommand::SetMuted(_)
        | VoiceCommand::SelectDevices { .. }
        | VoiceCommand::SourcesAdded(_)
        | VoiceCommand::SourcesRemoved(_)
        | VoiceCommand::SetVideoConstraints(_)
        | VoiceCommand::Stop => {}
    }
}

pub(super) async fn start_voice_session(
    ctx: &mut RuntimeContext,
    generation: u64,
    voice_cfg: VoiceSessionConfig,
) {
    stop_local_preview(ctx).await;
    if let Some(prev) = ctx.active_voice.take() {
        stop_voice_gracefully(prev).await;
    }
    ctx.voice_generation = generation;
    ctx.video_muted = voice_cfg.initial_video_muted;
    if ctx.endpoints.is_overridden() {
        info!("host audio/webcam capture disabled in loopback mode");
        return;
    }
    #[cfg(test)]
    if ctx.fake_io {
        ctx.active_voice = Some(super::handles::spawn_fake_voice_handle(
            generation,
            ctx.tx.clone(),
        ));
        return;
    }
    ctx.active_voice = Some(spawn_voice_handle(voice_cfg, generation, ctx.tx.clone()));
}
