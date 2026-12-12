//! `cpal` capture and playback stream builders and audio callback resampling.

use cpal::{
    Device, SampleFormat, Stream, StreamConfig, SupportedStreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use tracing::warn;

use super::{
    MAX_RING_SAMPLES, SampleQueue, StreamErrorHandle, device_name, lock_queue, select_device,
};
use crate::{
    codec::{downmix_to_mono, resample_mono},
    types::OPUS_SAMPLE_RATE,
};

#[derive(Debug, Clone, Copy)]
pub(crate) enum StreamKind {
    Input,
    Output,
}

impl StreamKind {
    const fn label(self) -> &'static str {
        if matches!(self, Self::Input) {
            "input"
        } else {
            "output"
        }
    }
}

pub(super) fn open_stream(
    host: &cpal::Host,
    kind: StreamKind,
    preferred: Option<&str>,
    queue: SampleQueue,
    errors: StreamErrorHandle,
) -> Result<(Stream, String), String> {
    let (device, supported) = resolve_device_and_config(host, kind, preferred)?;
    let name = device_name(&device).unwrap_or_else(|| "default".to_owned());
    let format = supported.sample_format();
    let cfg: StreamConfig = supported.into();
    let stream = build_stream_for_format(
        StreamSpec {
            device: &device,
            cfg,
            format,
            queue,
            errors,
        },
        kind,
    )?;
    let label = kind.label();
    stream
        .play()
        .map_err(|err| format!("{label} start failed: {err}"))?;
    Ok((stream, name))
}

fn resolve_device_and_config(
    host: &cpal::Host,
    kind: StreamKind,
    preferred: Option<&str>,
) -> Result<(Device, SupportedStreamConfig), String> {
    match kind {
        StreamKind::Input => {
            let device =
                select_device(host.input_devices(), preferred, host.default_input_device())
                    .ok_or_else(|| "no microphone found".to_owned())?;
            let cfg = device
                .default_input_config()
                .map_err(|err| format!("input config failed: {err}"))?;
            Ok((device, cfg))
        }
        StreamKind::Output => {
            let device = select_device(
                host.output_devices(),
                preferred,
                host.default_output_device(),
            )
            .ok_or_else(|| "no speaker/output found".to_owned())?;
            let cfg = device
                .default_output_config()
                .map_err(|err| format!("output config failed: {err}"))?;
            Ok((device, cfg))
        }
    }
}

struct StreamSpec<'a> {
    device: &'a Device,
    cfg: StreamConfig,
    format: SampleFormat,
    queue: SampleQueue,
    errors: StreamErrorHandle,
}

fn build_stream_for_format(spec: StreamSpec<'_>, kind: StreamKind) -> Result<Stream, String> {
    let (channels, rate) = (usize::from(spec.cfg.channels), spec.cfg.sample_rate);
    let label = kind.label();
    let errors = spec.errors;
    let err_cb = move |err| {
        warn!(kind = label, error = %err, "cpal audio stream error");
        errors.record(kind, format!("{err}"));
    };
    let queue = spec.queue;
    match (kind, spec.format) {
        (StreamKind::Input, SampleFormat::F32) => spec
            .device
            .build_input_stream(
                spec.cfg,
                move |data: &[f32], _| push_captured(&queue, data, channels, rate),
                err_cb,
                None,
            )
            .map_err(|e| format!("f32 input stream failed: {e}")),
        (StreamKind::Input, SampleFormat::I16) => spec
            .device
            .build_input_stream(
                spec.cfg,
                move |data: &[i16], _| push_captured_i16(&queue, data, channels, rate),
                err_cb,
                None,
            )
            .map_err(|e| format!("i16 input stream failed: {e}")),
        (StreamKind::Output, SampleFormat::F32) => spec
            .device
            .build_output_stream(
                spec.cfg,
                move |out: &mut [f32], _| fill_output_f32(&queue, out, channels, rate),
                err_cb,
                None,
            )
            .map_err(|e| format!("f32 output stream failed: {e}")),
        (StreamKind::Output, SampleFormat::I16) => spec
            .device
            .build_output_stream(
                spec.cfg,
                move |out: &mut [i16], _| fill_output_i16(&queue, out, channels, rate),
                err_cb,
                None,
            )
            .map_err(|e| format!("i16 output stream failed: {e}")),
        (_, other) => Err(format!("unsupported {label} sample format: {other:?}")),
    }
}

fn push_captured_i16(queue: &SampleQueue, data: &[i16], channels: usize, rate: u32) {
    let f32s: Vec<f32> = data.iter().map(|&s| f32::from(s) / 32_768.0).collect();
    push_captured(queue, &f32s, channels, rate);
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
