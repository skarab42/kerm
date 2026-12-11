//! Pure-Rust Opus 48 kHz mono codec wrapper (`opus1`), RMS VU metering, resampling, and mixing.

use std::collections::{HashMap, VecDeque};

use opus1::{Application, Bitrate, Channels, InbandFec, SampleRate};

use crate::{
    error::MeetMediaError,
    types::{OPUS_FRAME_SAMPLES, OPUS_SAMPLE_RATE},
};

/// Maximum encoded Opus packet buffer size in bytes.
const MAX_OPUS_PACKET_BYTES: usize = 1500;

/// Minimum dBFS floor mapped to `0.0` on the VU meter.
const VU_MIN_DB: f32 = -60.0;

/// Minimum normalized VU level considered active voice (below this clamps/decays to silence).
pub(crate) const VU_FLOOR: f32 = 0.02;

/// Stateful Opus 48 kHz mono encoder.
pub struct OpusEncoder {
    inner: opus1::OpusEncoder,
}

impl std::fmt::Debug for OpusEncoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpusEncoder")
            .field("sample_rate", &OPUS_SAMPLE_RATE)
            .finish()
    }
}

impl OpusEncoder {
    /// Creates a 48 kHz mono `VoIP` Opus encoder with in-band FEC enabled.
    ///
    /// # Errors
    /// Returns [`MeetMediaError::Codec`] if `opus1` initialization fails.
    pub fn new_voip() -> Result<Self, MeetMediaError> {
        let mut inner =
            opus1::OpusEncoder::new(SampleRate::Hz48000, Channels::Mono, Application::Voip)
                .map_err(|err| MeetMediaError::Codec(format!("encoder init failed: {err}")))?;
        inner.set_bitrate(Bitrate::Auto);
        inner.set_inband_fec(InbandFec::On);
        if let Err(err) = inner.set_packet_loss_perc(5) {
            tracing::warn!(error = %err, "failed to set Opus expected packet loss percentage");
        }
        Ok(Self { inner })
    }

    /// Encodes one 20 ms mono `f32` frame (`960` samples @ 48 kHz) into an Opus packet.
    ///
    /// # Errors
    /// Returns [`MeetMediaError::Codec`] if the frame length is wrong or encoding fails.
    pub fn encode_frame(&mut self, pcm: &[f32]) -> Result<Vec<u8>, MeetMediaError> {
        if pcm.len() != OPUS_FRAME_SAMPLES {
            return Err(MeetMediaError::Codec(format!(
                "expected {OPUS_FRAME_SAMPLES} samples, got {}",
                pcm.len()
            )));
        }
        let mut out = vec![0_u8; MAX_OPUS_PACKET_BYTES];
        let written = self
            .inner
            .encode(pcm, OPUS_FRAME_SAMPLES, &mut out)
            .map_err(|err| MeetMediaError::Codec(format!("encode failed: {err}")))?;
        out.truncate(written);
        Ok(out)
    }
}

/// Stateful Opus 48 kHz mono decoder (one instance per remote SSRC).
pub struct OpusDecoder {
    inner: opus1::OpusDecoder,
}

impl std::fmt::Debug for OpusDecoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpusDecoder")
            .field("sample_rate", &OPUS_SAMPLE_RATE)
            .finish()
    }
}

impl OpusDecoder {
    /// Creates a 48 kHz mono Opus decoder.
    ///
    /// # Errors
    /// Returns [`MeetMediaError::Codec`] if `opus1` initialization fails.
    pub fn new_mono() -> Result<Self, MeetMediaError> {
        let inner = opus1::OpusDecoder::new(SampleRate::Hz48000, Channels::Mono)
            .map_err(|err| MeetMediaError::Codec(format!("decoder init failed: {err}")))?;
        Ok(Self { inner })
    }

    /// Decodes a single Opus RTP payload into mono 48 kHz `f32` PCM samples.
    ///
    /// # Errors
    /// Returns [`MeetMediaError::Codec`] if decoding fails.
    pub fn decode_packet(&mut self, packet: &[u8]) -> Result<Vec<f32>, MeetMediaError> {
        let max_samples = OPUS_FRAME_SAMPLES * 6;
        let mut pcm = vec![0.0_f32; max_samples];
        let samples = self
            .inner
            .decode(packet, max_samples, &mut pcm)
            .map_err(|err| MeetMediaError::Codec(format!("decode failed: {err}")))?;
        pcm.truncate(samples);
        Ok(pcm)
    }
}

/// Computes a normalized perceptual VU level in `0.0..=1.0` from mono `f32` PCM (`-60..=0` dBFS).
#[must_use]
pub fn rms_vu_level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let v = f64::from(s);
            v * v
        })
        .sum();
    #[expect(
        clippy::cast_precision_loss,
        reason = "frame length is <= 5760 samples, exact in f64"
    )]
    let rms = (sum_sq / samples.len() as f64).sqrt();
    if rms <= 1e-6 {
        return 0.0;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "clamped dBFS fits comfortably in f32"
    )]
    let db = (20.0 * rms.log10()) as f32;
    ((db - VU_MIN_DB) / -VU_MIN_DB).clamp(0.0, 1.0)
}

/// Converts an RFC 6464 audio level (`0` = 0 dBov loudest, `±127` = silence) to `0.0..=1.0`.
///
/// Accepts both positive wire attenuation (`0..=127`) and `str0m`'s negative dBov (`-127..=0`).
#[must_use]
pub fn rfc6464_level_to_vu(level_dbov: i8) -> f32 {
    let atten = f32::from(level_dbov.unsigned_abs().min(127));
    if atten >= -VU_MIN_DB {
        return 0.0;
    }
    ((-atten - VU_MIN_DB) / -VU_MIN_DB).clamp(0.0, 1.0)
}

/// Converts a normalized VU level (`0.0..=1.0`) to an RFC 6464 dBov attenuation (`0..=127`).
#[must_use]
pub fn vu_to_rfc6464_dbov(vu: f32) -> i8 {
    if vu <= VU_FLOOR {
        return 127;
    }
    let db = ((1.0 - vu.clamp(0.0, 1.0)) * -VU_MIN_DB).round();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "clamped 0..=60 fits safely in i8"
    )]
    let atten = (db as i8).clamp(0, 127);
    atten
}

/// Applies smooth exponential decay to a VU level so meters fall cleanly to zero.
#[must_use]
pub fn decay_vu(val: f32) -> f32 {
    let next = val * 0.72;
    if next < VU_FLOOR { 0.0 } else { next }
}

/// Downmixes interleaved multi-channel PCM into mono `f32` samples.
#[must_use]
pub fn downmix_to_mono(interleaved: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return interleaved.to_vec();
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "audio channel count is small (<= 32)"
    )]
    let inv = 1.0_f32 / channels as f32;
    interleaved
        .chunks_exact(channels)
        .map(|frame| frame.iter().copied().sum::<f32>() * inv)
        .collect()
}

/// Linearly resamples mono PCM from `from_rate` Hz to `to_rate` Hz.
#[must_use]
pub fn resample_mono(input: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if input.is_empty() || from_rate == 0 || to_rate == 0 || from_rate == to_rate {
        return input.to_vec();
    }
    let ratio = f64::from(from_rate) / f64::from(to_rate);
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "buffer sizes are small positive audio chunks"
    )]
    let out_len = ((input.len() as f64) / ratio).round().max(1.0) as usize;
    let last_idx = input.len() - 1;
    let mut out = Vec::with_capacity(out_len);

    for i in 0..out_len {
        #[expect(
            clippy::cast_precision_loss,
            reason = "sample index is small positive integer"
        )]
        let src_pos = (i as f64) * ratio;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "src_pos is non-negative and bounded by input length"
        )]
        let idx = (src_pos.floor() as usize).min(last_idx);
        let next = (idx + 1).min(last_idx);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "fractional interpolation weight in 0..=1"
        )]
        let frac = (src_pos - src_pos.floor()) as f32;
        let sample = input[idx].mul_add(1.0 - frac, input[next] * frac);
        out.push(sample);
    }
    out
}

/// Mixes multiple mono frames into a single output buffer with soft tanh limiting.
#[must_use]
pub fn mix_mono_frames(frames: &[&[f32]]) -> Vec<f32> {
    let max_len = frames.iter().map(|f| f.len()).max().unwrap_or(0);
    if max_len == 0 {
        return Vec::new();
    }
    let mut mixed = vec![0.0_f32; max_len];
    for frame in frames {
        for (dst, &src) in mixed.iter_mut().zip(frame.iter()) {
            *dst += src;
        }
    }
    for sample in &mut mixed {
        if sample.abs() > 0.95 {
            *sample = sample.tanh();
        }
    }
    mixed
}

/// Maximum buffered 20 ms frames per remote SSRC before dropping oldest to bound latency.
const MAX_MIXER_QUEUE_FRAMES: usize = 4;

/// Per-SSRC playback mixer that combines concurrent remote speakers into single 20 ms frames.
#[derive(Debug, Default)]
pub struct PlaybackMixer {
    queues: HashMap<u32, VecDeque<Vec<f32>>>,
}

impl PlaybackMixer {
    /// Queues one decoded mono PCM frame for `ssrc`.
    pub fn push(&mut self, ssrc: u32, pcm: Vec<f32>) {
        if pcm.is_empty() {
            return;
        }
        let queue = self.queues.entry(ssrc).or_default();
        if queue.len() >= MAX_MIXER_QUEUE_FRAMES {
            queue.pop_front();
        }
        queue.push_back(pcm);
    }

    /// Pops one frame from each active SSRC queue and mixes them into a single playback frame.
    #[must_use]
    pub fn pop_mixed_frame(&mut self) -> Option<Vec<f32>> {
        let mut frames = Vec::with_capacity(self.queues.len());
        for queue in self.queues.values_mut() {
            if let Some(frame) = queue.pop_front() {
                frames.push(frame);
            }
        }
        self.queues.retain(|_, q| !q.is_empty());

        match frames.len() {
            0 => None,
            1 => frames.into_iter().next(),
            _ => {
                let slices: Vec<&[f32]> = frames.iter().map(Vec::as_slice).collect();
                Some(mix_mono_frames(&slices))
            }
        }
    }

    /// Returns `true` if any remote SSRC has more than two frames waiting (burst catch-up).
    #[must_use]
    pub fn has_backlog(&self) -> bool {
        self.queues.values().any(|q| q.len() > 2)
    }
}
