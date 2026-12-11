//! `cpal` capture and playback stream builders and audio callback resampling.

use cpal::{
    Device, SampleFormat, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use tracing::warn;

use super::{MAX_RING_SAMPLES, SampleQueue, device_name, lock_queue, select_device};
use crate::{
    codec::{downmix_to_mono, resample_mono},
    types::OPUS_SAMPLE_RATE,
};

pub(super) fn open_input_stream(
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

pub(super) fn open_output_stream(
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
