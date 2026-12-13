//! Video receive toggle, local webcam toggle, speaker pinning/cycling, and Colibri constraints.

use kerm_meet_media::{CameraDeviceStatus, VoiceCommand};
use kerm_meet_rt::MeetCommand;
use rust_i18n::t;

use super::Effect;
use crate::state::{AppState, VideoStageSource};

/// Enables (`muted = false`) or disables (`muted = true`) the local webcam and MUC `<videomuted>`.
pub(super) fn set_local_camera_muted(state: &mut AppState, muted: bool) -> Vec<Effect> {
    if !muted && matches!(state.camera_status, CameraDeviceStatus::Unavailable { .. }) {
        state.set_error_banner(t!("error.no_camera").into_owned());
        return Vec::new();
    }
    state.apply_local_camera_muted(muted);
    vec![
        Effect::SendMeetCommand(MeetCommand::SetVideoMuted(muted)),
        Effect::SendVoiceCommand(VoiceCommand::SetVideoMuted(muted)),
    ]
}

/// Sets remote video reception on or off and notifies JVB via Colibri `ReceiverVideoConstraints`.
pub(super) fn set_video_enabled(state: &mut AppState, enabled: bool) -> Vec<Effect> {
    state.video_enabled = enabled;
    if !enabled {
        state.video_frames.clear();
    }
    vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoConstraints(
        state.desired_video_constraints(),
    ))]
}

/// Cycles pinned video stage source (`None` Auto → remote speakers → local preview → `None` Auto).
pub(super) fn cycle_pinned_speaker(state: &mut AppState, forward: bool) -> Vec<Effect> {
    let candidates = state.video_stage_sources();
    if candidates.is_empty() {
        return Vec::new();
    }
    let slots = candidates.len() + 1;
    let current = state
        .pinned_video_source
        .as_ref()
        .and_then(|src| candidates.iter().position(|c| c == src))
        .map_or(0, |idx| idx + 1);
    let next = if forward {
        (current + 1) % slots
    } else {
        (current + slots - 1) % slots
    };
    state.pinned_video_source = if next == 0 {
        None
    } else {
        candidates.get(next - 1).cloned()
    };
    vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoConstraints(
        state.desired_video_constraints(),
    ))]
}

/// Toggles pin on `source` (pins if not pinned, returns to `Auto` if already pinned).
pub(super) fn toggle_pin_source(state: &mut AppState, source: VideoStageSource) -> Vec<Effect> {
    if state.pinned_video_source.as_ref() == Some(&source) {
        state.pinned_video_source = None;
    } else {
        match &source {
            VideoStageSource::LocalPreview => {}
            VideoStageSource::Remote(_) => state.video_enabled = true,
        }
        state.pinned_video_source = Some(source);
    }
    if !state.video_enabled {
        return Vec::new();
    }
    vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoConstraints(
        state.desired_video_constraints(),
    ))]
}
