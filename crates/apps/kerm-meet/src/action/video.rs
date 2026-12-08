//! Remote video receive toggle, speaker pinning/cycling, and Colibri constraint effects.

use kerm_meet_media::VoiceCommand;

use super::Effect;
use crate::state::AppState;

/// Sets remote video reception on or off and notifies JVB via Colibri `ReceiverVideoConstraints`.
pub(super) fn set_video_enabled(state: &mut AppState, enabled: bool) -> Vec<Effect> {
    state.video_enabled = enabled;
    if !enabled {
        state.video_frames.clear();
        state.video_frame_seq = state.video_frame_seq.wrapping_add(1);
    }
    vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoConstraints(
        state.desired_video_constraints(),
    ))]
}

/// Cycles pinned remote video speaker (`None` Auto → ep0 → ep1 → … → `None` Auto).
pub(super) fn cycle_pinned_speaker(state: &mut AppState, forward: bool) -> Vec<Effect> {
    let candidates = state.remote_video_endpoints();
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
    state.video_frame_seq = state.video_frame_seq.wrapping_add(1);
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
        state.video_enabled = true;
    }
    state.video_frame_seq = state.video_frame_seq.wrapping_add(1);
    vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoConstraints(
        state.desired_video_constraints(),
    ))]
}
