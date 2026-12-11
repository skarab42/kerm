//! Domain types, device descriptors, VU-meter snapshots, commands, and events for `kerm-meet-media`.

use std::collections::HashMap;

use kerm_meet_rt::{ExtDiscoService, JingleAnswer, JingleOffer, JingleSourceUpdate};

use crate::{colibri::VideoConstraints, video::DecodedVideoFrame};

/// Sample rate mandated by `WebRTC` Opus (48 kHz).
pub const OPUS_SAMPLE_RATE: u32 = 48_000;

/// Standard `WebRTC` Opus frame duration in milliseconds (20 ms).
pub const OPUS_FRAME_MS: u32 = 20;

/// Number of mono samples in one 20 ms 48 kHz Opus frame (`960`) as `u32` for RTP timestamps.
pub(crate) const OPUS_FRAME_SAMPLES_U32: u32 = (OPUS_SAMPLE_RATE * OPUS_FRAME_MS) / 1_000;

/// Number of mono samples in one 20 ms 48 kHz Opus frame (`960`).
pub const OPUS_FRAME_SAMPLES: usize = OPUS_FRAME_SAMPLES_U32 as usize;

/// Single discovered audio input or output device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDeviceInfo {
    /// Human-readable OS device name.
    pub name: String,
    /// True when this device is currently the OS default.
    pub is_default: bool,
}

/// Snapshot of available local audio input and output devices.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioDevices {
    /// Available capture devices (microphones).
    pub inputs: Vec<AudioDeviceInfo>,
    /// Available playback devices (speakers / headphones).
    pub outputs: Vec<AudioDeviceInfo>,
}

/// Availability status of local audio hardware.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioDeviceStatus {
    /// Both input and output streams are active.
    Ready {
        /// Active microphone name.
        input_name: String,
        /// Active speaker/headphone name.
        output_name: String,
    },
    /// Output is active, but no microphone is available (listen-only mode).
    ListenOnly {
        /// Active speaker/headphone name.
        output_name: String,
        /// Short diagnostic reason why capture is unavailable.
        reason: String,
    },
    /// No audio output device is available (signaling/chat-only mode).
    Unavailable {
        /// Short diagnostic reason.
        reason: String,
    },
}

impl AudioDeviceStatus {
    /// Returns `true` when a live microphone capture stream is available.
    #[must_use]
    pub const fn has_input(&self) -> bool {
        matches!(self, Self::Ready { .. })
    }
}

/// Single discovered local webcam device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraDeviceInfo {
    /// Human-readable OS camera name.
    pub name: String,
    /// True when this camera is the default (first discovered) device.
    pub is_default: bool,
}

/// Availability status of local webcam hardware.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum CameraDeviceStatus {
    /// Camera capture is not currently active (muted/stopped).
    #[default]
    Idle,
    /// Local webcam is actively capturing and streaming VP8 video.
    Active {
        /// Active webcam human-readable name.
        name: String,
    },
    /// No webcam could be opened (absent, busy, or permission denied).
    Unavailable {
        /// Short diagnostic reason.
        reason: String,
    },
}

/// High-level `WebRTC` voice transport state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceState {
    /// Waiting for a Jingle `session-initiate` offer from Jicofo.
    Idle,
    /// Negotiating ICE/DTLS-SRTP (and optional TURN relay).
    Connecting,
    /// ICE + DTLS-SRTP connected and streaming Opus audio.
    Connected {
        /// True when media is routed via a TURN relay (`turns` TCP:443).
        relayed: bool,
    },
    /// Voice session closed or failed.
    Disconnected,
}

/// Normalized audio-level snapshot (`0.0..=1.0`) for local mic and remote participants.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AudioLevelSnapshot {
    /// Local microphone RMS level (`0.0` when muted or unavailable).
    pub local_level: f32,
    /// Per-participant normalized level keyed by MUC `endpoint_id`.
    pub remote_levels: HashMap<String, f32>,
}

/// Configuration for launching a voice session in response to a Jingle offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceSessionConfig {
    /// Incoming Jingle `session-initiate` offer from Jicofo.
    pub offer: JingleOffer,
    /// Discovered XEP-0215 TURN/STUN services (credentials redacted in `Debug`).
    pub extdisco: Vec<ExtDiscoService>,
    /// Preferred microphone name (`None` = OS default).
    pub input_device: Option<String>,
    /// Preferred speaker/headphone name (`None` = OS default).
    pub output_device: Option<String>,
    /// Preferred local webcam name (`None` = OS default).
    pub camera_device: Option<String>,
    /// Initial local microphone mute state.
    pub initial_muted: bool,
    /// Initial local webcam mute state (`true` = camera off).
    pub initial_video_muted: bool,
    /// Initial Colibri receiver video constraints sent once the bridge channel opens.
    pub initial_video_constraints: VideoConstraints,
}

/// Outbound events emitted by the voice engine to the UI runtime.
#[derive(Debug, Clone)]
pub enum VoiceEvent {
    /// Generated Jingle `session-accept` answer ready to send via `kerm-meet-rt`.
    JingleAnswerReady(JingleAnswer),
    /// `WebRTC` voice transport state changed.
    StateChanged(VoiceState),
    /// Local audio hardware availability or selected device changed.
    DeviceStatusChanged(AudioDeviceStatus),
    /// Local webcam capture status changed (`Idle`, `Active`, or `Unavailable`).
    CameraStatusChanged(CameraDeviceStatus),
    /// Throttled VU-meter levels update (~12–15 Hz while active).
    LevelsUpdated(AudioLevelSnapshot),
    /// JVB reported a new dominant speaker endpoint ID over the Colibri bridge channel.
    DominantSpeakerChanged(String),
    /// Decoded remote VP8 video frame (throttled <= 20 FPS, best-effort).
    VideoFrame(DecodedVideoFrame),
    /// Captured local webcam RGBA frame for local preview (throttled <= 20 FPS, best-effort).
    LocalVideoFrame(DecodedVideoFrame),
    /// Non-fatal voice engine warning or error.
    Error(String),
}

/// Inbound commands controlling a running voice session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceCommand {
    /// Mute or unmute local microphone transmission.
    SetMuted(bool),
    /// Enable (`false`) or disable (`true`) local webcam capture and VP8 video transmission.
    SetVideoMuted(bool),
    /// Switch local input and/or output audio devices live.
    SelectDevices {
        /// Preferred input device name (`None` = OS default).
        input: Option<String>,
        /// Preferred output device name (`None` = OS default).
        output: Option<String>,
    },
    /// Switch local webcam device live (`None` = OS default).
    SelectCamera(Option<String>),
    /// Register newly announced remote SSRCs (`source-add`).
    SourcesAdded(JingleSourceUpdate),
    /// Remove departed remote SSRCs (`source-remove`).
    SourcesRemoved(JingleSourceUpdate),
    /// Update receiver-side Colibri video constraints (`maxHeight`, pinned endpoint).
    SetVideoConstraints(VideoConstraints),
    /// Cleanly stop `WebRTC`, TURN relay, and audio streams.
    Stop,
}
