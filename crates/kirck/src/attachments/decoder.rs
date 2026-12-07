//! Pure-Rust PNG, JPEG, and animated GIF decoder + truecolor half-block (`▀`) renderer.

use std::io::Cursor;

use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};
use rust_i18n::t;
use zune_png::zune_core::{colorspace::ColorSpace, result::DecodingResult};

/// Maximum animated GIF frames decoded into memory for preview playback.
const MAX_GIF_FRAMES: usize = 60;

/// Maximum image dimension (width or height) accepted for decoding to guard memory.
const MAX_IMAGE_DIM: u32 = 8192;

/// Single decoded RGBA8 image frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RgbaFrame {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: Vec<u8>,
}

/// Decodes PNG, JPEG, or animated GIF bytes into one or more [`RgbaFrame`]s.
pub(crate) fn decode_image_frames(bytes: &[u8]) -> Result<Vec<RgbaFrame>, String> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        decode_png(bytes).map(|f| vec![f])
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        decode_jpeg(bytes).map(|f| vec![f])
    } else if bytes.starts_with(b"GIF8") {
        decode_gif(bytes)
    } else {
        Err(t!("media.preview_unsupported").into_owned())
    }
}

/// Renders an [`RgbaFrame`] into truecolor half-block (`▀`) Ratatui lines fitting `max_w × max_h`.
#[must_use]
pub(crate) fn render_frame_halfblocks(
    frame: &RgbaFrame,
    max_w: u16,
    max_h: u16,
) -> Vec<Line<'static>> {
    if frame.width == 0 || frame.height == 0 || max_w == 0 || max_h == 0 {
        return Vec::new();
    }
    let (draw_w, draw_h_px) = fit_aspect(frame.width, frame.height, max_w, max_h);
    let draw_rows = draw_h_px.div_ceil(2).max(1);
    let pad_left = usize::from(max_w).saturating_sub(usize::from(draw_w)) / 2;

    let mut lines = Vec::with_capacity(usize::from(draw_rows));
    for row in 0..draw_rows {
        let mut spans = Vec::with_capacity(usize::from(draw_w) + 1);
        if pad_left > 0 {
            spans.push(Span::raw(" ".repeat(pad_left)));
        }
        let y_top = map_coord(u32::from(row) * 2, u32::from(draw_h_px), frame.height);
        let y_bot = map_coord(u32::from(row) * 2 + 1, u32::from(draw_h_px), frame.height);
        for col in 0..draw_w {
            let x = map_coord(u32::from(col), u32::from(draw_w), frame.width);
            let top = sample_rgb(frame, x, y_top);
            let bot = sample_rgb(frame, x, y_bot);
            spans.push(Span::styled("▀", Style::default().fg(top).bg(bot)));
        }
        lines.push(Line::from(spans));
    }
    lines
}

fn decode_png(bytes: &[u8]) -> Result<RgbaFrame, String> {
    let mut decoder = zune_png::PngDecoder::new(Cursor::new(bytes));
    let result = decoder
        .decode()
        .map_err(|_| t!("media.preview_decode_failed").into_owned())?;
    let pixels = match result {
        DecodingResult::U8(buf) => buf,
        DecodingResult::U16(buf) => buf.into_iter().map(|v| (v >> 8) as u8).collect(),
        _ => return Err(t!("media.preview_unsupported").into_owned()),
    };
    let (w, h) = decoder
        .dimensions()
        .ok_or_else(|| t!("media.preview_decode_failed").into_owned())?;
    let (width, height) = validate_dims(w, h)?;
    let cs = decoder.colorspace().unwrap_or(ColorSpace::RGBA);
    let rgba = to_rgba8(&pixels, cs)?;
    Ok(RgbaFrame {
        width,
        height,
        rgba,
    })
}

fn decode_jpeg(bytes: &[u8]) -> Result<RgbaFrame, String> {
    let mut decoder = zune_jpeg::JpegDecoder::new(Cursor::new(bytes));
    let pixels = decoder
        .decode()
        .map_err(|_| t!("media.preview_decode_failed").into_owned())?;
    let info = decoder
        .info()
        .ok_or_else(|| t!("media.preview_decode_failed").into_owned())?;
    let (width, height) = validate_dims(usize::from(info.width), usize::from(info.height))?;
    let cs = decoder.output_colorspace().unwrap_or(ColorSpace::RGB);
    let rgba = to_rgba8(&pixels, cs)?;
    Ok(RgbaFrame {
        width,
        height,
        rgba,
    })
}

fn decode_gif(bytes: &[u8]) -> Result<Vec<RgbaFrame>, String> {
    let mut opts = gif::DecodeOptions::new();
    opts.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = opts
        .read_info(Cursor::new(bytes))
        .map_err(|_| t!("media.preview_decode_failed").into_owned())?;
    let width = u32::from(decoder.width());
    let height = u32::from(decoder.height());
    if width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
        return Err(t!("media.preview_decode_failed").into_owned());
    }
    let mut canvas = vec![0_u8; (width as usize) * (height as usize) * 4];
    let mut frames = Vec::new();
    while frames.len() < MAX_GIF_FRAMES
        && let Ok(Some(frame)) = decoder.read_next_frame()
    {
        composite_gif_frame(&mut canvas, width, height, frame);
        frames.push(RgbaFrame {
            width,
            height,
            rgba: canvas.clone(),
        });
    }
    if frames.is_empty() {
        return Err(t!("media.preview_decode_failed").into_owned());
    }
    Ok(frames)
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

fn validate_dims(w: usize, h: usize) -> Result<(u32, u32), String> {
    let width = u32::try_from(w).unwrap_or(0);
    let height = u32::try_from(h).unwrap_or(0);
    if width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
        return Err(t!("media.preview_decode_failed").into_owned());
    }
    Ok((width, height))
}

fn to_rgba8(pixels: &[u8], cs: ColorSpace) -> Result<Vec<u8>, String> {
    match cs {
        ColorSpace::RGBA => Ok(pixels.to_vec()),
        ColorSpace::RGB => {
            let mut out = Vec::with_capacity((pixels.len() / 3) * 4);
            for chunk in pixels.as_chunks::<3>().0 {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            Ok(out)
        }
        ColorSpace::Luma => {
            let mut out = Vec::with_capacity(pixels.len() * 4);
            for &g in pixels {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            Ok(out)
        }
        ColorSpace::LumaA => {
            let mut out = Vec::with_capacity(pixels.len() * 2);
            for chunk in pixels.as_chunks::<2>().0 {
                out.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
            Ok(out)
        }
        _ => Err(t!("media.preview_unsupported").into_owned()),
    }
}

fn fit_aspect(src_w: u32, src_h: u32, max_w: u16, max_h: u16) -> (u16, u16) {
    let avail_w = u64::from(max_w);
    let avail_h = u64::from(max_h) * 2;
    let sw = u64::from(src_w);
    let sh = u64::from(src_h);
    let (w, h) = if sw * avail_h >= sh * avail_w {
        let h = (sh * avail_w).div_ceil(sw).max(1);
        (avail_w, h.min(avail_h))
    } else {
        let w = (sw * avail_h).div_ceil(sh).max(1);
        (w.min(avail_w), avail_h)
    };
    (
        u16::try_from(w).unwrap_or(max_w).max(1),
        u16::try_from(h).unwrap_or(max_h * 2).max(1),
    )
}

fn map_coord(dst: u32, dst_len: u32, src_len: u32) -> u32 {
    if dst_len == 0 || src_len == 0 {
        return 0;
    }
    let mapped = u64::from(dst) * u64::from(src_len) / u64::from(dst_len);
    u32::try_from(mapped).unwrap_or(0).min(src_len - 1)
}

fn sample_rgb(frame: &RgbaFrame, col: u32, row: u32) -> Color {
    let idx = ((row as usize) * (frame.width as usize) + (col as usize)) * 4;
    if idx + 3 >= frame.rgba.len() {
        return Color::Rgb(24, 24, 32);
    }
    let alpha = u16::from(frame.rgba[idx + 3]);
    let inv = 255 - alpha;
    let red = u8::try_from((u16::from(frame.rgba[idx]) * alpha + 24 * inv) / 255).unwrap_or(24);
    let green =
        u8::try_from((u16::from(frame.rgba[idx + 1]) * alpha + 24 * inv) / 255).unwrap_or(24);
    let blue =
        u8::try_from((u16::from(frame.rgba[idx + 2]) * alpha + 32 * inv) / 255).unwrap_or(32);
    Color::Rgb(red, green, blue)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_animated_gif_and_renders_halfblocks() {
        let gif_bytes: &[u8] = &[
            0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x04, 0x00, 0x04, 0x00, 0x91, 0x00, 0x00, 0xFF,
            0x40, 0xA0, 0x40, 0xE0, 0xD0, 0x20, 0x20, 0x40, 0xFF, 0xFF, 0xFF, 0x21, 0xFF, 0x0B,
            0x4E, 0x45, 0x54, 0x53, 0x43, 0x41, 0x50, 0x45, 0x32, 0x2E, 0x30, 0x03, 0x01, 0x00,
            0x00, 0x00, 0x21, 0xF9, 0x04, 0x04, 0x28, 0x00, 0x00, 0x00, 0x2C, 0x00, 0x00, 0x00,
            0x00, 0x04, 0x00, 0x04, 0x00, 0x00, 0x02, 0x04, 0x84, 0x8F, 0xA9, 0x0B, 0x00, 0x21,
            0xF9, 0x04, 0x04, 0x28, 0x00, 0x00, 0x00, 0x2C, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00,
            0x04, 0x00, 0x00, 0x02, 0x04, 0x8C, 0x8F, 0xA9, 0x0B, 0x00, 0x3B,
        ];
        let frames = decode_image_frames(gif_bytes);
        assert!(frames.is_ok());
        if let Ok(frames) = frames {
            assert_eq!(frames.len(), 2);
            let lines = render_frame_halfblocks(&frames[0], 16, 8);
            assert_eq!(lines.len(), 8);
        }
    }
}
