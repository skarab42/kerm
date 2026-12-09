//! Video receive toggle, local webcam toggle, speaker pinning/cycling, and Colibri constraints.

use kerm_meet_media::{CameraDeviceStatus, VoiceCommand};
use kerm_meet_rt::MeetCommand;
use rust_i18n::t;

use super::Effect;
use crate::state::{AppState, LOCAL_PREVIEW_ENDPOINT};

/// Enables (`muted = false`) or disables (`muted = true`) the local webcam and MUC `<videomuted>`.
pub(super) fn set_local_camera_muted(state: &mut AppState, muted: bool) -> Vec<Effect> {
    if !muted && matches!(state.camera_status, CameraDeviceStatus::Unavailable { .. }) {
        state.banner = Some(t!("error.no_camera").into_owned());
        return Vec::new();
    }
    state.local_media.video_muted = muted;
    if muted {
        state.local_video_frame = None;
        if state.pinned_video_endpoint.as_deref() == Some(LOCAL_PREVIEW_ENDPOINT) {
            state.pinned_video_endpoint = None;
        }
    }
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
    let candidates = state.video_stage_endpoints();
    if candidates.is_empty() {
        return Vec::new();
    }
    let slots = candidates.len() + 1;
    let current = state
        .pinned_video_endpoint
        .as_ref()
        .and_then(|ep| candidates.iter().position(|c| c == ep))
        .map_or(0, |idx| idx + 1);
    let next = if forward {
        (current + 1) % slots
    } else {
        (current + slots - 1) % slots
    };
    state.pinned_video_endpoint = if next == 0 {
        None
    } else {
        candidates.get(next - 1).cloned()
    };
    vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoConstraints(
        state.desired_video_constraints(),
    ))]
}

/// Toggles pin on `endpoint_id` (pins if not pinned, returns to `Auto` if already pinned).
pub(super) fn toggle_pin_endpoint(state: &mut AppState, endpoint_id: &str) -> Vec<Effect> {
    if state.pinned_video_endpoint.as_deref() == Some(endpoint_id) {
        state.pinned_video_endpoint = None;
    } else {
        state.pinned_video_endpoint = Some(endpoint_id.to_owned());
        if endpoint_id != LOCAL_PREVIEW_ENDPOINT {
            state.video_enabled = true;
        }
    }
    if !state.video_enabled {
        return Vec::new();
    }
    vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoConstraints(
        state.desired_video_constraints(),
    ))]
}
