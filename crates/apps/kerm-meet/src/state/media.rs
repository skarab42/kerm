//! Effective local media indicators and transient media state for the Meet room.

use kerm_meet_media::{AudioDeviceStatus, AudioLevelSnapshot, CameraDeviceStatus, VoiceState};
use kerm_meet_rt::{ConnectionState, MediaFlags};

use super::AppState;

impl AppState {
    /// Applies connection and device availability to the user's media preferences.
    pub(crate) fn effective_local_media(&self) -> MediaFlags {
        let room_connected = self.connection == ConnectionState::Connected;
        let voice_connected =
            room_connected && matches!(self.voice_state, VoiceState::Connected { .. });
        MediaFlags {
            audio_muted: !voice_connected
                || self.local_media.audio_muted
                || !self
                    .audio_status
                    .as_ref()
                    .is_some_and(AudioDeviceStatus::has_input),
            video_muted: !room_connected
                || self.local_media.video_muted
                || !matches!(self.camera_status, CameraDeviceStatus::Active { .. }),
            raised_hand: self.local_media.raised_hand,
        }
    }

    /// Updates local audio mute state and zeroes the local level meter when muted.
    pub(crate) const fn apply_local_audio_muted(&mut self, muted: bool) {
        self.local_media.audio_muted = muted;
        if muted {
            self.audio_levels.local_level = 0.0;
        }
    }

    /// Clears transient voice/media state (levels, speaker, video frames, and camera status).
    pub(crate) fn clear_voice_media_state(&mut self) {
        self.audio_levels = AudioLevelSnapshot::default();
        self.dominant_speaker = None;
        self.video_frames.clear();
        self.local_video_frame = None;
        self.camera_status = CameraDeviceStatus::Idle;
    }
}
