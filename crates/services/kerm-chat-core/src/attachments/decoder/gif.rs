//! Animated GIF frame decoding and canvas disposal helpers.

use std::{io::Cursor, time::Duration};

use kerm_app::RgbaFrame;

use super::{
    DEFAULT_FRAME_DELAY, DecodedImageFrame, ImageDecodeError, MAX_ANIMATED_FRAMES,
    MAX_TOTAL_RGBA_BYTES, checked_rgba_bytes, validate_dims,
};

pub(super) fn decode_gif(bytes: &[u8]) -> Result<Vec<DecodedImageFrame>, ImageDecodeError> {
    let mut opts = gif::DecodeOptions::new();
    opts.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = opts.read_info(Cursor::new(bytes)).map_err(|err| {
        tracing::debug!(error = %err, "GIF header decode failed");
        ImageDecodeError::Failed
    })?;
    let (width, height) =
        validate_dims(usize::from(decoder.width()), usize::from(decoder.height()))?;
    let frame_bytes = checked_rgba_bytes(width, height)?;
    let max_frames = (MAX_TOTAL_RGBA_BYTES / frame_bytes).min(MAX_ANIMATED_FRAMES);
    if max_frames == 0 {
        return Err(ImageDecodeError::Failed);
    }
    let mut canvas = vec![0_u8; frame_bytes];
    let mut frames = Vec::new();
    while frames.len() < max_frames {
        match decoder.read_next_frame() {
            Ok(Some(frame)) => {
                let prev = (frame.dispose == gif::DisposalMethod::Previous).then(|| canvas.clone());
                composite_gif_frame(&mut canvas, width, height, frame);
                frames.push(DecodedImageFrame {
                    frame: RgbaFrame {
                        width,
                        height,
                        rgba: canvas.clone(),
                    },
                    delay: gif_frame_delay(frame.delay),
                });
                apply_gif_disposal(&mut canvas, width, height, frame, prev);
            }
            Ok(None) => break,
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    decoded_frames = frames.len(),
                    "GIF frame decode failed; stopping animation decode"
                );
                break;
            }
        }
    }
    if frames.is_empty() {
        return Err(ImageDecodeError::Failed);
    }
    Ok(frames)
}

const fn gif_frame_delay(delay_centis: u16) -> Duration {
    if delay_centis <= 1 {
        DEFAULT_FRAME_DELAY
    } else {
        Duration::from_millis((delay_centis as u64) * 10)
    }
}

fn apply_gif_disposal(
    canvas: &mut Vec<u8>,
    cw: u32,
    ch: u32,
    frame: &gif::Frame<'_>,
    prev_canvas: Option<Vec<u8>>,
) {
    match frame.dispose {
        gif::DisposalMethod::Background => clear_gif_frame_rect(canvas, cw, ch, frame),
        gif::DisposalMethod::Previous => {
            if let Some(prev) = prev_canvas {
                *canvas = prev;
            }
        }
        gif::DisposalMethod::Any | gif::DisposalMethod::Keep => {}
    }
}

fn clear_gif_frame_rect(canvas: &mut [u8], cw: u32, ch: u32, frame: &gif::Frame<'_>) {
    let cw = cw as usize;
    let ch = ch as usize;
    let start_x = usize::from(frame.left).min(cw);
    let end_x = usize::from(frame.left)
        .saturating_add(usize::from(frame.width))
        .min(cw);
    let start_y = usize::from(frame.top).min(ch);
    let end_y = usize::from(frame.top)
        .saturating_add(usize::from(frame.height))
        .min(ch);
    for dy in start_y..end_y {
        let row_start = (dy * cw + start_x) * 4;
        let row_end = (dy * cw + end_x) * 4;
        if let Some(slice) = canvas.get_mut(row_start..row_end) {
            slice.fill(0);
        }
    }
}

fn composite_gif_frame(canvas: &mut [u8], cw: u32, ch: u32, frame: &gif::Frame<'_>) {
    let fx = usize::from(frame.left);
    let fy = usize::from(frame.top);
    let fw = usize::from(frame.width);
    let fh = usize::from(frame.height);
    let cw = cw as usize;
    let ch = ch as usize;

    for row in 0..fh {
        let dy = fy + row;
        if dy >= ch {
            continue;
        }
        for col in 0..fw {
            let dx = fx + col;
            if dx >= cw {
                continue;
            }
            let src_i = (row * fw + col) * 4;
            let dst_i = (dy * cw + dx) * 4;
            if src_i + 3 < frame.buffer.len() && dst_i + 3 < canvas.len() {
                let alpha = frame.buffer[src_i + 3];
                if alpha > 0 {
                    canvas[dst_i..dst_i + 4].copy_from_slice(&frame.buffer[src_i..src_i + 4]);
                }
            }
        }
    }
}
