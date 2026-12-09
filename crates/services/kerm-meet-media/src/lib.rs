//! Pure-Rust `WebRTC` (`str0m`), TURN (`turns` TCP:443), Opus 48 kHz (`opus1`), and `cpal` audio engine.
//!
//! Strictly locale-agnostic and UI-free.

pub mod audio;
pub mod codec;
pub mod colibri;
mod colibri_ws;
pub mod error;
pub mod jingle_sdp;
pub mod session;
pub mod turn;
pub mod types;
pub mod video;
pub mod webrtc;

pub use audio::{AudioPipeline, list_audio_devices};
pub use codec::{
    OpusDecoder, OpusEncoder, PlaybackMixer, downmix_to_mono, mix_mono_frames, resample_mono,
    rfc6464_level_to_vu, rms_vu_level,
};
pub use colibri::{
    ColibriEvent, DEFAULT_VIDEO_MAX_HEIGHT, HD_VIDEO_MAX_HEIGHT, VideoConstraints,
    encode_receiver_video_constraints, parse_colibri_message,
};
pub use error::MeetMediaError;
pub use jingle_sdp::{jingle_offer_to_sdp, sdp_answer_to_jingle};
pub use session::run_voice_session;
pub use turn::{TurnRelay, select_turns_service};
pub use types::{
    AudioDeviceInfo, AudioDeviceStatus, AudioDevices, AudioLevelSnapshot, OPUS_FRAME_MS,
    OPUS_FRAME_SAMPLES, OPUS_SAMPLE_RATE, VoiceCommand, VoiceEvent, VoiceSessionConfig, VoiceState,
};
pub use video::{
    DecodedVideoFrame, EncodedVideoFrame, MAX_VIDEO_HEIGHT, MAX_VIDEO_WIDTH, i420_to_rgba,
};
pub use webrtc::{PeerOutput, VoicePeer};
