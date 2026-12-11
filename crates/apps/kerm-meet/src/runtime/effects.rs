//! Effect dispatch and Meet/WebRTC session lifecycle helpers for `kerm-meet`.

use kerm_meet_media::VoiceSessionConfig;
use kerm_meet_rt::{DisplayName, MeetSessionConfig, RoomName};
use tracing::warn;

use super::{
    RuntimeContext,
    devices::{
        save_audio_devices, save_camera_device, save_recent_room, save_theme_preset,
        spawn_camera_enumeration, spawn_device_enumeration,
    },
    handles::{
        disconnect_gracefully, spawn_session_handle, spawn_voice_handle, stop_voice_gracefully,
    },
};
use crate::action::Effect;

pub(super) async fn shutdown_sessions(ctx: &mut RuntimeContext) {
    if let Some(voice) = ctx.active_voice.take() {
        stop_voice_gracefully(voice).await;
    }
    if let Some(handle) = ctx.active_session.take() {
        disconnect_gracefully(handle).await;
    }
}

pub(super) async fn dispatch_effects(ctx: &mut RuntimeContext, effects: Vec<Effect>) {
    for effect in effects {
        dispatch_one_effect(ctx, effect).await;
    }
}

async fn dispatch_one_effect(ctx: &mut RuntimeContext, effect: Effect) {
    match effect {
        Effect::Connect {
            generation,
            room,
            nick,
        } => start_meet_session(ctx, generation, room, nick).await,
        Effect::SendMeetCommand(cmd) => send_meet_cmd(ctx, cmd),
        Effect::DisconnectSession => shutdown_sessions(ctx).await,
        Effect::StartVoice { generation, config } => {
            start_voice_session(ctx, generation, *config).await;
        }
        Effect::SendVoiceCommand(cmd) => send_voice_cmd(ctx, cmd),
        Effect::StopVoice => stop_active_voice(ctx).await,
        Effect::LoadAudioDevices { generation } => {
            spawn_device_enumeration(generation, ctx.tx.clone());
        }
        Effect::LoadCameraDevices { generation } => {
            spawn_camera_enumeration(generation, ctx.tx.clone());
        }
        Effect::RecordRecentRoom { room, nick } => {
            save_recent_room(&ctx.store, &mut ctx.config, &room, nick);
        }
        Effect::SaveAudioDevices { input, output } => {
            save_audio_devices(&ctx.store, &mut ctx.config, input, output);
        }
        Effect::SaveCameraDevice(camera) => save_camera_device(&ctx.store, &mut ctx.config, camera),
        Effect::SaveTheme(preset) => save_theme_preset(&ctx.store, &mut ctx.config, preset),
    }
}

async fn stop_active_voice(ctx: &mut RuntimeContext) {
    if let Some(voice) = ctx.active_voice.take() {
        stop_voice_gracefully(voice).await;
    }
}

fn send_meet_cmd(ctx: &RuntimeContext, cmd: kerm_meet_rt::MeetCommand) {
    if let Some(handle) = &ctx.active_session
        && let Err(err) = handle.cmd_tx.try_send(cmd)
    {
        warn!(error = %err, "failed to enqueue Meet signaling command");
    }
}

fn send_voice_cmd(ctx: &RuntimeContext, cmd: kerm_meet_media::VoiceCommand) {
    if let Some(voice) = &ctx.active_voice
        && let Err(err) = voice.cmd_tx.try_send(cmd)
    {
        warn!(error = %err, "failed to enqueue Meet voice command");
    }
}

async fn start_voice_session(
    ctx: &mut RuntimeContext,
    generation: u64,
    voice_cfg: VoiceSessionConfig,
) {
    if let Some(prev) = ctx.active_voice.take() {
        stop_voice_gracefully(prev).await;
    }
    ctx.active_voice = Some(spawn_voice_handle(voice_cfg, generation, ctx.tx.clone()));
}

async fn start_meet_session(
    ctx: &mut RuntimeContext,
    generation: u64,
    room: RoomName,
    nick: DisplayName,
) {
    shutdown_sessions(ctx).await;

    let session_cfg = MeetSessionConfig::production(room, nick);
    ctx.active_session = Some(spawn_session_handle(
        session_cfg,
        generation,
        ctx.tx.clone(),
    ));
}
