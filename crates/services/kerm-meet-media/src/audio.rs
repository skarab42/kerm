//! Cross-platform `cpal` audio device enumeration and capture/playback streams with graceful degradation.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use cpal::{
    Device, SampleFormat, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use tracing::warn;

use crate::{
    codec::{downmix_to_mono, resample_mono},
    types::{
        AudioDeviceInfo, AudioDeviceStatus, AudioDevices, OPUS_FRAME_SAMPLES, OPUS_SAMPLE_RATE,
    },
};

/// Maximum buffered mono samples (~200 ms @ 48 kHz) to bound latency and memory.
const MAX_RING_SAMPLES: usize = OPUS_FRAME_SAMPLES * 10;

/// Shared bounded mono 48 kHz sample queue between `cpal` audio threads and the `WebRTC` loop.
type SampleQueue = Arc<Mutex<VecDeque<f32>>>;

/// Enumerates all available OS audio input and output devices.
#[must_use]
pub fn list_audio_devices() -> AudioDevices {
    let host = cpal::default_host();
    let default_in = host.default_input_device().and_then(|d| device_name(&d));
    let default_out = host.default_output_device().and_then(|d| device_name(&d));

    let inputs = host.input_devices().map_or_else(
        |err| {
            warn!(error = %err, "failed to enumerate audio input devices");
            Vec::new()
        },
        |devs| collect_device_infos(devs, default_in.as_deref()),
    );
    let outputs = host.output_devices().map_or_else(
        |err| {
            warn!(error = %err, "failed to enumerate audio output devices");
            Vec::new()
        },
        |devs| collect_device_infos(devs, default_out.as_deref()),
    );

    AudioDevices { inputs, outputs }
}

/// Live local audio I/O streams (gracefully optional when hardware is missing).
pub struct AudioPipeline {
    _input_stream: Option<Stream>,
    _output_stream: Option<Stream>,
    capture_queue: SampleQueue,
    playback_queue: SampleQueue,
    status: AudioDeviceStatus,
}

impl std::fmt::Debug for AudioPipeline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioPipeline")
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

impl AudioPipeline {
    /// Opens capture and playback streams for the preferred device names (falling back to OS defaults).
    #[must_use]
    pub fn open(preferred_input: Option<&str>, preferred_output: Option<&str>) -> Self {
        let host = cpal::default_host();
        let capture_queue: SampleQueue =
            Arc::new(Mutex::new(VecDeque::with_capacity(MAX_RING_SAMPLES)));
        let playback_queue: SampleQueue =
            Arc::new(Mutex::new(VecDeque::with_capacity(MAX_RING_SAMPLES)));

        let output_res = open_output_stream(&host, preferred_output, Arc::clone(&playback_queue));
        let input_res = open_input_stream(&host, preferred_input, Arc::clone(&capture_queue));

        let (output_stream, input_stream, status) = match (output_res, input_res) {
            (Ok((out_s, out_name)), Ok((in_s, in_name))) => (
                Some(out_s),
                Some(in_s),
                AudioDeviceStatus::Ready {
                    input_name: in_name,
                    output_name: out_name,
                },
            ),
            (Ok((out_s, out_name)), Err(in_err)) => (
                Some(out_s),
                None,
                AudioDeviceStatus::ListenOnly {
                    output_name: out_name,
                    reason: in_err,
                },
            ),
            (Err(out_err), _) => (
                None,
                None,
                AudioDeviceStatus::Unavailable { reason: out_err },
            ),
        };

        Self {
            _input_stream: input_stream,
            _output_stream: output_stream,
            capture_queue,
            playback_queue,
            status,
        }
    }

    /// Returns the current local hardware availability status.
    #[must_use]
    pub const fn status(&self) -> &AudioDeviceStatus {
        &self.status
    }

    /// Pops one 20 ms mono 48 kHz frame (`960` samples) from the capture queue if available.
    #[must_use]
    pub fn pop_capture_frame(&self) -> Option<Vec<f32>> {
        let mut queue = lock_queue(&self.capture_queue);
        if queue.len() < OPUS_FRAME_SAMPLES {
            return None;
        }
        let frame: Vec<f32> = queue.drain(..OPUS_FRAME_SAMPLES).collect();
        drop(queue);
        Some(frame)
    }

    /// Pushes decoded 48 kHz mono samples into the playback queue (dropping oldest on overflow).
    pub fn push_playback_samples(&self, samples: &[f32]) {
        let mut queue = lock_queue(&self.playback_queue);
        for &s in samples {
            if queue.len() >= MAX_RING_SAMPLES {
                queue.pop_front();
            }
            queue.push_back(s);
        }
    }
}

fn lock_queue(queue: &SampleQueue) -> std::sync::MutexGuard<'_, VecDeque<f32>> {
    match queue.lock() {
        Ok(guard) => guard,
        Err(poisoned) => {
            warn!("audio sample queue mutex poisoned; recovering");
            poisoned.into_inner()
        }
    }
}

fn collect_device_infos<I>(devices: I, default_name: Option<&str>) -> Vec<AudioDeviceInfo>
where
    I: Iterator<Item = Device>,
{
    let mut out = Vec::new();
    for dev in devices {
        if let Some(name) = device_name(&dev) {
            let is_default = default_name.is_some_and(|d| d == name);
            out.push(AudioDeviceInfo { name, is_default });
        }
    }
    out
}

fn device_name(device: &Device) -> Option<String> {
    device
        .description()
        .ok()
        .map(|d| d.name().to_owned())
        .filter(|n| !n.trim().is_empty())
}

fn select_device<I, E>(
    devices: Result<I, E>,
    preferred: Option<&str>,
    fallback: Option<Device>,
) -> Option<Device>
where
    I: Iterator<Item = Device>,
    E: std::fmt::Display,
{
    if let Some(target) = preferred {
        match devices {
            Ok(devs) => {
                if let Some(found) = devs
                    .into_iter()
                    .find(|d| device_name(d).as_deref() == Some(target))
                {
                    return Some(found);
                }
            }
            Err(err) => {
                warn!(
                    target,
                    error = %err,
                    "failed to enumerate audio devices; falling back to default"
                );
            }
        }
    }
    fallback
}

fn open_input_stream(
    host: &cpal::Host,
    preferred: Option<&str>,
    queue: SampleQueue,
) -> Result<(Stream, String), String> {
    let device = select_device(host.input_devices(), preferred, host.default_input_device())
        .ok_or_else(|| "no microphone found".to_owned())?;
    let name = device_name(&device).unwrap_or_else(|| "default".to_owned());
    let supported = device
        .default_input_config()
        .map_err(|err| format!("input config failed: {err}"))?;
    let format = supported.sample_format();
    let cfg: StreamConfig = supported.into();
    let stream = build_input_for_format(&device, &cfg, format, queue)?;
    stream
        .play()
        .map_err(|err| format!("input start failed: {err}"))?;
    Ok((stream, name))
}

fn build_input_for_format(
    device: &Device,
    cfg: &StreamConfig,
    format: SampleFormat,
    queue: SampleQueue,
) -> Result<Stream, String> {
    let (channels, rate) = (usize::from(cfg.channels), cfg.sample_rate);
    let err_cb = |err| warn!(error = %err, "cpal input stream error");
    match format {
        SampleFormat::F32 => device
            .build_input_stream(
                *cfg,
                move |data: &[f32], _| push_captured(&queue, data, channels, rate),
                err_cb,
                None,
            )
            .map_err(|e| format!("f32 input stream failed: {e}")),
        SampleFormat::I16 => device
            .build_input_stream(
                *cfg,
                move |data: &[i16], _| {
                    let f32s: Vec<f32> = data.iter().map(|&s| f32::from(s) / 32_768.0).collect();
                    push_captured(&queue, &f32s, channels, rate);
                },
                err_cb,
                None,
            )
            .map_err(|e| format!("i16 input stream failed: {e}")),
        other => Err(format!("unsupported input sample format: {other:?}")),
    }
}

fn push_captured(queue: &SampleQueue, data: &[f32], channels: usize, rate: u32) {
    let mono = downmix_to_mono(data, channels);
    let resampled = resample_mono(&mono, rate, OPUS_SAMPLE_RATE);
    let mut q = lock_queue(queue);
    for sample in resampled {
        if q.len() >= MAX_RING_SAMPLES {
            q.pop_front();
        }
        q.push_back(sample);
    }
}

fn open_output_stream(
    host: &cpal::Host,
    preferred: Option<&str>,
    queue: SampleQueue,
) -> Result<(Stream, String), String> {
    let device = select_device(
        host.output_devices(),
        preferred,
        host.default_output_device(),
    )
    .ok_or_else(|| "no speaker/output found".to_owned())?;
    let name = device_name(&device).unwrap_or_else(|| "default".to_owned());
    let supported = device
        .default_output_config()
        .map_err(|err| format!("output config failed: {err}"))?;
    let format = supported.sample_format();
    let cfg: StreamConfig = supported.into();
    let stream = build_output_for_format(&device, &cfg, format, queue)?;
    stream
        .play()
        .map_err(|err| format!("output start failed: {err}"))?;
    Ok((stream, name))
}

fn build_output_for_format(
    device: &Device,
    cfg: &StreamConfig,
    format: SampleFormat,
    queue: SampleQueue,
) -> Result<Stream, String> {
    let (channels, rate) = (usize::from(cfg.channels), cfg.sample_rate);
    let err_cb = |err| warn!(error = %err, "cpal output stream error");
    match format {
        SampleFormat::F32 => device
            .build_output_stream(
                *cfg,
                move |out: &mut [f32], _| fill_output_f32(&queue, out, channels, rate),
                err_cb,
                None,
            )
            .map_err(|e| format!("f32 output stream failed: {e}")),
        SampleFormat::I16 => device
            .build_output_stream(
                *cfg,
                move |out: &mut [i16], _| fill_output_i16(&queue, out, channels, rate),
                err_cb,
                None,
            )
            .map_err(|e| format!("i16 output stream failed: {e}")),
        other => Err(format!("unsupported output sample format: {other:?}")),
    }
}

fn fill_output_f32(queue: &SampleQueue, out: &mut [f32], channels: usize, rate: u32) {
    let mono = pop_resampled_output(queue, out.len() / channels.max(1), rate);
    for (frame, &sample) in out.chunks_mut(channels.max(1)).zip(mono.iter()) {
        frame.fill(sample);
    }
}

fn fill_output_i16(queue: &SampleQueue, out: &mut [i16], channels: usize, rate: u32) {
    let mono = pop_resampled_output(queue, out.len() / channels.max(1), rate);
    for (frame, &sample) in out.chunks_mut(channels.max(1)).zip(mono.iter()) {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "clamped -1..=1 scaled by 32767 fits in i16"
        )]
        let s16 = (sample.clamp(-1.0, 1.0) * 32_767.0) as i16;
        frame.fill(s16);
    }
}

fn pop_resampled_output(queue: &SampleQueue, needed_frames: usize, target_rate: u32) -> Vec<f32> {
    if needed_frames == 0 {
        return Vec::new();
    }
    let ratio = f64::from(OPUS_SAMPLE_RATE) / f64::from(target_rate.max(1));
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "small positive audio buffer frame counts"
    )]
    let src_needed = ((needed_frames as f64) * ratio).ceil().max(1.0) as usize;
    let mut raw = Vec::with_capacity(src_needed);
    {
        let mut q = lock_queue(queue);
        for _ in 0..src_needed {
            raw.push(q.pop_front().unwrap_or(0.0));
        }
    }
    let mut resampled = resample_mono(&raw, OPUS_SAMPLE_RATE, target_rate);
    resampled.resize(needed_frames, 0.0);
    resampled
}
