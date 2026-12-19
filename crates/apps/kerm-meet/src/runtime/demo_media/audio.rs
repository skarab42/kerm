//! Deterministic speech-like VU-meter level synthesis and active-speaker rotation.

use std::collections::HashMap;

use kerm_meet_media::AudioLevelSnapshot;

use super::DemoParticipant;

pub(super) const SPEAKER_TURN_TICKS: u64 = 35;

/// Selects the active speaker among unmuted participants, alternating every ~3.5 seconds.
pub(super) fn select_active_speaker(
    participants: &[DemoParticipant],
    tick_idx: u64,
) -> Option<&DemoParticipant> {
    let unmuted: Vec<&DemoParticipant> = participants.iter().filter(|p| !p.audio_muted).collect();
    if unmuted.is_empty() {
        return None;
    }
    let turn = usize::try_from(tick_idx / SPEAKER_TURN_TICKS).unwrap_or(0);
    unmuted.get(turn % unmuted.len()).copied()
}

/// Synthesizes a deterministic, speech-like audio level in `0.0..=1.0` for `tick_idx`.
#[expect(
    clippy::cast_precision_loss,
    reason = "demo animation tick wrapped to small range before f32 conversion"
)]
pub(super) fn synthesize_speech_level(tick_idx: u64, is_active: bool, seed: u8) -> f32 {
    if !is_active {
        return 0.0;
    }
    let wrapped = (tick_idx % 3_600) as f32;
    let t = wrapped * 0.1;
    let phase = f32::from(seed) * 0.37;
    let wave_a = t.mul_add(4.3, phase).sin();
    let wave_b = f32::mul_add(phase, 1.3, t * 9.7).sin();
    let syllable = 0.18_f32.mul_add(wave_b, 0.28_f32.mul_add(wave_a, 0.52));
    let phrase_gate = 0.35_f32.mul_add(t.mul_add(1.15, phase).cos(), 0.65);
    (syllable * phrase_gate).clamp(0.0, 1.0)
}

/// Builds a normalized [`AudioLevelSnapshot`] for all unmuted participants.
pub(super) fn build_audio_levels(
    participants: &[DemoParticipant],
    active_endpoint: Option<&str>,
    tick_idx: u64,
) -> AudioLevelSnapshot {
    let mut local_level = 0.0_f32;
    let mut remote_levels = HashMap::new();
    for p in participants.iter().filter(|p| !p.audio_muted) {
        let is_active = active_endpoint == Some(p.endpoint_id.as_str());
        let seed = p.endpoint_id.bytes().fold(0_u8, u8::wrapping_add);
        let level = synthesize_speech_level(tick_idx, is_active, seed);
        if p.is_self {
            local_level = level;
        } else {
            remote_levels.insert(p.endpoint_id.clone(), level);
        }
    }
    AudioLevelSnapshot {
        local_level,
        remote_levels,
    }
}
