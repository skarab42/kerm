//! Cross-platform `cpal` audio device enumeration and capture/playback streams with graceful degradation.

mod streams;
#[cfg(test)]
mod tests;

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use cpal::{
    Device, Stream,
    traits::{DeviceTrait, HostTrait},
};
use tracing::warn;

use self::streams::{StreamKind, open_stream};
use crate::types::{AudioDeviceInfo, AudioDeviceStatus, AudioDevices, OPUS_FRAME_SAMPLES};

/// Maximum buffered mono samples (~200 ms @ 48 kHz) to bound latency and memory.
const MAX_RING_SAMPLES: usize = OPUS_FRAME_SAMPLES * 10;

/// Shared bounded mono 48 kHz sample queue between `cpal` audio threads and the `WebRTC` loop.
type SampleQueue = Arc<Mutex<VecDeque<f32>>>;

#[derive(Debug, Default)]
struct AudioStreamErrors {
    input_error: Option<String>,
    output_error: Option<String>,
}

/// Shared handle allowing `cpal` stream error callbacks to report runtime device failures.
#[derive(Debug, Clone, Default)]
pub(crate) struct StreamErrorHandle(Arc<Mutex<AudioStreamErrors>>);

impl StreamErrorHandle {
    pub(crate) fn record(&self, kind: StreamKind, reason: String) {
        let mut guard = lock_mutex(&self.0, "audio stream error");
        let slot = match kind {
            StreamKind::Input => &mut guard.input_error,
            StreamKind::Output => &mut guard.output_error,
        };
        if slot.is_none() {
            *slot = Some(reason);
        }
        drop(guard);
    }
}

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
    input_stream: Option<Stream>,
    output_stream: Option<Stream>,
    capture_queue: SampleQueue,
    playback_queue: SampleQueue,
    errors: StreamErrorHandle,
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
        let capture_queue = new_sample_queue();
        let playback_queue = new_sample_queue();
        let errors = StreamErrorHandle::default();

        let output_res = open_stream(
            &host,
            StreamKind::Output,
            preferred_output,
            Arc::clone(&playback_queue),
            errors.clone(),
        );
        let input_res = open_stream(
            &host,
            StreamKind::Input,
            preferred_input,
            Arc::clone(&capture_queue),
            errors.clone(),
        );
        let (output_stream, input_stream, status) = resolve_open_status(output_res, input_res);

        Self {
            input_stream,
            output_stream,
            capture_queue,
            playback_queue,
            errors,
            status,
        }
    }

    /// Builds an inactive [`AudioPipeline`] reporting an [`AudioDeviceStatus::Unavailable`] error.
    #[must_use]
    pub(crate) fn unavailable(reason: String) -> Self {
        Self {
            input_stream: None,
            output_stream: None,
            capture_queue: new_sample_queue(),
            playback_queue: new_sample_queue(),
            errors: StreamErrorHandle::default(),
            status: AudioDeviceStatus::Unavailable { reason },
        }
    }

    /// Creates a `Ready` pipeline paired with its error handle for deterministic stream-failure tests.
    #[cfg(test)]
    pub(crate) fn ready_for_test(input_name: &str, output_name: &str) -> (Self, StreamErrorHandle) {
        let errors = StreamErrorHandle::default();
        let pipeline = Self {
            input_stream: None,
            output_stream: None,
            capture_queue: Arc::new(Mutex::new(VecDeque::with_capacity(MAX_RING_SAMPLES))),
            playback_queue: Arc::new(Mutex::new(VecDeque::with_capacity(MAX_RING_SAMPLES))),
            errors: errors.clone(),
            status: AudioDeviceStatus::Ready {
                input_name: input_name.to_owned(),
                output_name: output_name.to_owned(),
            },
        };
        (pipeline, errors)
    }

    /// Returns the current local hardware availability status.
    #[must_use]
    pub const fn status(&self) -> &AudioDeviceStatus {
        &self.status
    }

    /// Polls for runtime `cpal` stream failures and applies one-shot status degradation.
    #[must_use]
    pub fn poll_status_change(&mut self) -> Option<AudioDeviceStatus> {
        let mut errs = lock_mutex(&self.errors.0, "audio stream error");
        if let Some(reason) = errs.output_error.take()
            && !matches!(self.status, AudioDeviceStatus::Unavailable { .. })
        {
            errs.input_error = None;
            drop(errs);
            self.input_stream = None;
            self.output_stream = None;
            lock_queue(&self.capture_queue).clear();
            lock_queue(&self.playback_queue).clear();
            self.status = AudioDeviceStatus::Unavailable { reason };
            return Some(self.status.clone());
        }
        if let Some(reason) = errs.input_error.take()
            && let AudioDeviceStatus::Ready { output_name, .. } = &self.status
        {
            let output_name = output_name.clone();
            drop(errs);
            self.input_stream = None;
            lock_queue(&self.capture_queue).clear();
            self.status = AudioDeviceStatus::ListenOnly {
                output_name,
                reason,
            };
            return Some(self.status.clone());
        }
        None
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

fn new_sample_queue() -> SampleQueue {
    Arc::new(Mutex::new(VecDeque::with_capacity(MAX_RING_SAMPLES)))
}

fn resolve_open_status(
    output_res: Result<(Stream, String), String>,
    input_res: Result<(Stream, String), String>,
) -> (Option<Stream>, Option<Stream>, AudioDeviceStatus) {
    match (output_res, input_res) {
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
    }
}

fn lock_queue(queue: &SampleQueue) -> std::sync::MutexGuard<'_, VecDeque<f32>> {
    lock_mutex(queue, "audio sample queue")
}

fn lock_mutex<'a, T>(mutex: &'a Mutex<T>, label: &str) -> std::sync::MutexGuard<'a, T> {
    mutex.lock().unwrap_or_else(|poisoned| {
        warn!(label, "audio mutex poisoned; recovering");
        poisoned.into_inner()
    })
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
