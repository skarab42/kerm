//! Cross-platform `cpal` audio device enumeration and capture/playback streams with graceful degradation.

mod streams;

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use cpal::{
    Device, Stream,
    traits::{DeviceTrait, HostTrait},
};
use tracing::warn;

use self::streams::{open_input_stream, open_output_stream};
use crate::types::{AudioDeviceInfo, AudioDeviceStatus, AudioDevices, OPUS_FRAME_SAMPLES};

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
